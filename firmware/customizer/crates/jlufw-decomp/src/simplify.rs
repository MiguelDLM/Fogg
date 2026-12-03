//! Registers to variables, and the usual clean-ups.

use std::collections::{HashMap, HashSet};

use crate::analyze::frame_uses;
use crate::e::*;

pub const SLOT: Var = 5000;
pub const PARAM_STK: Var = 8000;
const WEB: Var = 100_000;

pub fn eval(op: Op, a: u32, b: u32) -> Option<u32> {
    let (x, y) = (a as i32, b as i32);
    let sh = |n: u32| n > 31;
    Some(match op {
        Op::Add => a.wrapping_add(b),
        Op::Sub => a.wrapping_sub(b),
        Op::Mul => a.wrapping_mul(b),
        Op::And => a & b,
        Op::Or => a | b,
        Op::Xor => a ^ b,
        Op::Shl => if sh(b) { 0 } else { a << b },
        Op::Shr => if sh(b) { 0 } else { a >> b },
        Op::Sar => (x >> b.min(31)) as u32,
        Op::Ror => a.rotate_right(b & 31),
        Op::DivU if b != 0 => a / b,
        Op::DivS if b != 0 => x.wrapping_div(y) as u32,
        Op::Eq => (a == b) as u32,
        Op::Ne => (a != b) as u32,
        Op::LtU => (a < b) as u32,
        Op::LeU => (a <= b) as u32,
        Op::GtU => (a > b) as u32,
        Op::GeU => (a >= b) as u32,
        Op::LtS => (x < y) as u32,
        Op::LeS => (x <= y) as u32,
        Op::GtS => (x > y) as u32,
        Op::GeS => (x >= y) as u32,
        _ => return None,
    })
}

fn is_bool(e: &E) -> bool {
    match e {
        E::Bin(op, ..) => matches!(
            op,
            Op::Eq | Op::Ne | Op::LtU | Op::LeU | Op::GtU | Op::GeU | Op::LtS | Op::LeS | Op::GtS | Op::GeS | Op::LAnd | Op::LOr
        ),
        E::FCmp(..) | E::LNot(_) => true,
        _ => false,
    }
}

pub fn negate(e: E) -> E {
    match e {
        E::Bin(op, a, b) => {
            let n = match op {
                Op::Eq => Op::Ne,
                Op::Ne => Op::Eq,
                Op::LtU => Op::GeU,
                Op::GeU => Op::LtU,
                Op::GtU => Op::LeU,
                Op::LeU => Op::GtU,
                Op::LtS => Op::GeS,
                Op::GeS => Op::LtS,
                Op::GtS => Op::LeS,
                Op::LeS => Op::GtS,
                Op::LAnd => return E::Bin(Op::LOr, Box::new(negate(*a)), Box::new(negate(*b))),
                Op::LOr => return E::Bin(Op::LAnd, Box::new(negate(*a)), Box::new(negate(*b))),
                _ => return E::bin(Op::Eq, E::Bin(op, a, b), E::C(0)),
            };
            E::Bin(n, a, b)
        }
        E::LNot(a) => *a,
        E::FCmp(..) => E::LNot(Box::new(e)),
        e => E::bin(Op::Eq, e, E::C(0)),
    }
}

/// Largest value an expression can take, when that is obvious.
fn bound(e: &E) -> u64 {
    match e {
        E::C(c) => *c as u64,
        E::Load(W::B, false, _) => 0xFF,
        E::Load(W::H, false, _) => 0xFFFF,
        E::Ext(_, _, l, false) => match **l {
            E::C(l) if l < 32 => (1u64 << l) - 1,
            _ => u32::MAX as u64,
        },
        E::Bin(Op::And, a, b) => bound(a).min(bound(b)),
        e if is_bool(e) => 1,
        _ => u32::MAX as u64,
    }
}

/// One local rewrite.
fn step(e: &mut E) {
    let n = match e {
        E::Bin(op, a, b) => {
            let op = *op;
            if let (E::C(x), E::C(y)) = (&**a, &**b) {
                if let Some(v) = eval(op, *x, *y) {
                    *e = E::C(v);
                    return;
                }
            }
            // Constants to the right.
            if matches!(**a, E::C(_)) && matches!(op, Op::Add | Op::Mul | Op::And | Op::Or | Op::Xor | Op::Eq | Op::Ne) {
                std::mem::swap(a, b);
            }
            match (op, &**a, &**b) {
                (Op::Add, E::Frame(o), E::C(c)) => E::Frame(o.wrapping_add(*c as i32)),
                (Op::Sub, E::Frame(o), E::C(c)) => E::Frame(o.wrapping_sub(*c as i32)),
                (Op::Sub, x, E::C(c)) if *c != 0 => E::bin(Op::Add, x.clone(), E::C(c.wrapping_neg())),
                (Op::Add | Op::Sub | Op::Or | Op::Xor | Op::Shl | Op::Shr | Op::Sar, x, E::C(0)) => x.clone(),
                (Op::Mul, x, E::C(1)) => x.clone(),
                (Op::Mul | Op::And, _, E::C(0)) => E::C(0),
                (Op::And, x, E::C(u32::MAX)) => x.clone(),
                // Addresses: one constant, at the end.
                (Op::Add, E::Bin(Op::Add, x, k), E::C(c)) if matches!(**k, E::C(_)) => {
                    let E::C(k) = **k else { unreachable!() };
                    E::bin(Op::Add, (**x).clone(), E::C(k.wrapping_add(*c)))
                }
                (Op::Add, E::Bin(Op::Add, x, k), y) if matches!(**k, E::C(_)) => {
                    E::bin(Op::Add, E::bin(Op::Add, (**x).clone(), y.clone()), (**k).clone())
                }
                (Op::Add, x, E::Bin(Op::Add, y, k)) if matches!(**k, E::C(_)) => {
                    E::bin(Op::Add, E::bin(Op::Add, x.clone(), (**y).clone()), (**k).clone())
                }
                (Op::Shl, E::Bin(Op::Add, x, k), E::C(n)) if matches!(**k, E::C(_)) && *n < 32 => {
                    let E::C(k) = **k else { unreachable!() };
                    E::bin(Op::Add, E::bin(Op::Shl, (**x).clone(), E::C(*n)), E::C(k << n))
                }
                (Op::And, E::Bin(Op::And, x, k), E::C(c)) if matches!(**k, E::C(_)) => {
                    let E::C(k) = **k else { unreachable!() };
                    E::bin(Op::And, (**x).clone(), E::C(k & c))
                }
                (Op::And, x, E::C(c)) if (*c as u64 + 1).is_power_of_two() && bound(x) <= *c as u64 => x.clone(),
                (Op::Ne, x, E::C(0)) if is_bool(x) => x.clone(),
                (Op::Eq, x, E::C(1)) if is_bool(x) => x.clone(),
                (Op::Eq, x, E::C(0)) if is_bool(x) => negate(x.clone()),
                (Op::Ne, x, E::C(1)) if is_bool(x) => negate(x.clone()),
                (Op::Xor, x, E::C(1)) if is_bool(x) => negate(x.clone()),
                (Op::LtU, x, E::C(1)) => E::bin(Op::Eq, x.clone(), E::C(0)),
                (Op::GeU, x, E::C(1)) => E::bin(Op::Ne, x.clone(), E::C(0)),
                (Op::GtU, x, E::C(0)) => E::bin(Op::Ne, x.clone(), E::C(0)),
                (Op::LeU, x, E::C(0)) => E::bin(Op::Eq, x.clone(), E::C(0)),
                (Op::Eq | Op::Ne, E::Bin(Op::Add, x, k), E::C(c)) if matches!(**k, E::C(_)) => {
                    let E::C(k) = **k else { unreachable!() };
                    E::Bin(op, x.clone(), Box::new(E::C(c.wrapping_sub(k))))
                }
                _ => return,
            }
        }
        E::Ext(a, p, l, s) => match (&**p, &**l) {
            (E::C(p), E::C(l)) => {
                let (p, l) = (*p & 31, *l);
                if l == 0 {
                    *e = E::C(0);
                    return;
                }
                if let E::C(v) = **a {
                    let v = v >> p;
                    let sh = 32 - l.min(32);
                    *e = E::C(if *s { ((v << sh) as i32 >> sh) as u32 } else { v << sh >> sh });
                    return;
                }
                if p == 0 && l >= 32 {
                    (**a).clone()
                } else if p == 0 && !*s && bound(a) < 1u64 << l {
                    (**a).clone()
                } else if p == 0 && *s {
                    match &**a {
                        E::Load(W::B, false, x) if l == 8 => E::Load(W::B, true, x.clone()),
                        E::Load(W::H, false, x) if l == 16 => E::Load(W::H, true, x.clone()),
                        _ => return,
                    }
                } else {
                    return;
                }
            }
            _ => return,
        },
        E::Lo(a) => match &**a {
            E::Pair(_, l) => (**l).clone(),
            E::Bin64(Op::Add, x, y) => E::bin(Op::Add, E::lo((**x).clone()), E::lo((**y).clone())),
            E::Func("smull" | "umull", v) => E::bin(Op::Mul, v[0].clone(), v[1].clone()),
            _ => return,
        },
        E::Hi(a) => match &**a {
            E::Pair(h, _) => (**h).clone(),
            _ => return,
        },
        E::Pair(h, l) => match (&**h, &**l) {
            (E::Hi(x), E::Lo(y)) if x == y => (**x).clone(),
            _ => return,
        },
        E::LNot(a) if is_bool(a) && !matches!(**a, E::FCmp(..)) => negate((**a).clone()),
        _ => return,
    };
    *e = n;
    for k in e.kids_mut() {
        step(k);
    }
    step(e);
}

pub fn fold(e: &mut E) {
    e.rewrite(&mut step);
}

/// Stack slots become variables when nothing takes their address.
fn slots(f: &mut Func) {
    let mut acc: HashMap<i32, W> = HashMap::new();
    let mut ok = true;
    let mut note = |o: i32, d: Option<W>| {
        if o >= 0 {
            return;
        }
        match d {
            None => ok = false,
            Some(w) => {
                if *acc.entry(o).or_insert(w) != w {
                    ok = false
                }
            }
        }
    };
    for b in &f.blocks {
        for s in &b.s {
            if let S::Store(w, E::Frame(o), v) = s {
                note(*o, Some(*w));
                frame_uses(v, &mut |o, d| note(o, d.map(|x| x.0)));
            } else {
                for e in s.exprs() {
                    frame_uses(e, &mut |o, d| note(o, d.map(|x| x.0)));
                }
            }
        }
        for e in b.t.exprs() {
            frame_uses(e, &mut |o, d| note(o, d.map(|x| x.0)));
        }
    }
    // Overlaps, with double words split in two.
    let mut parts: HashMap<i32, i32> = HashMap::new();
    for (o, w) in &acc {
        match w {
            W::D => {
                parts.insert(*o, 4);
                parts.insert(*o + 4, 4);
            }
            W::W => {
                parts.insert(*o, 4);
            }
            W::H => {
                parts.insert(*o, 2);
            }
            W::B => {
                parts.insert(*o, 1);
            }
        }
    }
    let mut v: Vec<_> = parts.iter().map(|(a, b)| (*a, *b)).collect();
    v.sort_unstable();
    for p in v.windows(2) {
        ok &= p[0].0 + p[0].1 <= p[1].0;
    }
    for (o, w) in &acc {
        if *w == W::D {
            ok &= acc.get(&(o + 4)).is_none_or(|w| *w == W::W) && parts[o] == 4;
        }
    }
    f.mem = !ok;
    let params = !f.varargs;
    let var = |o: i32| -> Var {
        if o >= 0 {
            PARAM_STK + o as u32 / 4
        } else {
            SLOT + (-o) as u32
        }
    };
    let can = move |o: i32| if o >= 0 { params } else { ok };
    let load = |e: &mut E| {
        if let E::Load(w, s, a) = e {
            if let E::Frame(o) = **a {
                if can(o) {
                    let v = E::V(var(o));
                    let ext = |n: u32| E::Ext(Box::new(v.clone()), Box::new(E::C(0)), Box::new(E::C(n)), *s);
                    *e = match w {
                        W::W => v,
                        W::H => ext(16),
                        W::B => ext(8),
                        W::D => E::Pair(Box::new(E::V(var(o + 4))), Box::new(v)),
                    };
                }
            }
        }
    };
    let mut tmp = f.wide.iter().copied().max().unwrap_or(0).max(900_000) + 1;
    for b in &mut f.blocks {
        let mut out = Vec::with_capacity(b.s.len());
        for mut s in std::mem::take(&mut b.s) {
            for e in s.exprs_mut() {
                e.rewrite(&mut |e| load(e));
            }
            match s {
                S::Store(W::D, E::Frame(o), v) if can(o) => {
                    f.wide.insert(tmp);
                    out.push(S::Set(tmp, v));
                    out.push(S::Set(var(o), E::lo(E::V(tmp))));
                    out.push(S::Set(var(o + 4), E::hi(E::V(tmp))));
                    tmp += 1;
                }
                S::Store(_, E::Frame(o), v) if can(o) => out.push(S::Set(var(o), v)),
                s => out.push(s),
            }
        }
        b.s = out;
        for e in b.t.exprs_mut() {
            e.rewrite(&mut |e| load(e));
        }
    }
}

/// Two registers returned together are one 64-bit value.
fn wide_results(f: &mut Func, rets: &dyn Fn(&CallS) -> Vec<u8>) {
    let mut next = 950_000;
    for b in &mut f.blocks {
        let mut out = Vec::with_capacity(b.s.len());
        for s in std::mem::take(&mut b.s) {
            if let S::Call(mut c) = s {
                if rets(&c).starts_with(&[0, 1]) && c.rets.iter().any(|r| r.0 < 2) {
                    let t = next;
                    next += 1;
                    f.wide.insert(t);
                    let old = std::mem::take(&mut c.rets);
                    c.rets.push((0x40, t));
                    c.rets.extend(old.iter().filter(|r| r.0 > 1));
                    out.push(S::Call(c));
                    for (r, v) in old {
                        match r {
                            0 => out.push(S::Set(v, E::lo(E::V(t)))),
                            1 => out.push(S::Set(v, E::hi(E::V(t)))),
                            _ => {}
                        }
                    }
                } else {
                    out.push(S::Call(c));
                }
            } else {
                out.push(s);
            }
        }
        b.s = out;
    }
}

/// What a variable is when it has a role on entry.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Role {
    Reg(u8),
    Stack(u32),
}

#[derive(Default, Debug)]
pub struct Vars {
    pub params: HashMap<Var, Role>,
    /// Read before being written on some path: start at zero.
    pub undef: HashSet<Var>,
}

/// Split each register into independent variables (def-use webs).
fn webs(f: &mut Func) -> Vars {
    #[derive(Clone, Copy)]
    struct D {
        var: Var,
    }
    let mut defs: Vec<D> = Vec::new();
    let mut by_var: HashMap<Var, Vec<usize>> = HashMap::new();
    let mut add = |var: Var, defs: &mut Vec<D>| {
        defs.push(D { var });
        by_var.entry(var).or_default().push(defs.len() - 1);
        defs.len() - 1
    };
    // Entry definitions for everything that is read anywhere.
    let mut entry: HashMap<Var, usize> = HashMap::new();
    let mut all: HashSet<Var> = HashSet::new();
    for b in &f.blocks {
        for s in &b.s {
            for e in s.exprs() {
                e.vars(&mut |v| {
                    all.insert(v);
                });
            }
        }
        for e in b.t.exprs() {
            e.vars(&mut |v| {
                all.insert(v);
            });
        }
    }
    let mut all: Vec<Var> = all.into_iter().collect();
    all.sort_unstable();
    for v in all {
        let d = add(v, &mut defs);
        entry.insert(v, d);
    }
    let mut at: HashMap<(usize, usize, usize), usize> = HashMap::new();
    for (bi, b) in f.blocks.iter().enumerate() {
        for (si, s) in b.s.iter().enumerate() {
            match s {
                S::Set(v, _) => {
                    at.insert((bi, si, 0), add(*v, &mut defs));
                }
                S::Call(c) => {
                    for (k, r) in c.rets.iter().enumerate() {
                        at.insert((bi, si, k), add(r.1, &mut defs));
                    }
                }
                _ => {}
            }
        }
    }
    let nd = defs.len();
    let words = nd.div_ceil(64);
    let n = f.blocks.len();
    let mut gen = vec![vec![0u64; words]; n];
    let mut kill = vec![vec![0u64; words]; n];
    for (bi, b) in f.blocks.iter().enumerate() {
        let mut last: HashMap<Var, usize> = HashMap::new();
        for (si, s) in b.s.iter().enumerate() {
            match s {
                S::Set(v, _) => {
                    last.insert(*v, at[&(bi, si, 0)]);
                }
                S::Call(c) => {
                    for (k, r) in c.rets.iter().enumerate() {
                        last.insert(r.1, at[&(bi, si, k)]);
                    }
                }
                _ => {}
            }
        }
        for (v, d) in last {
            for x in &by_var[&v] {
                kill[bi][x / 64] |= 1 << (x % 64);
            }
            gen[bi][d / 64] |= 1 << (d % 64);
        }
    }
    let mut inn = vec![vec![0u64; words]; n];
    for d in entry.values() {
        inn[0][d / 64] |= 1 << (d % 64);
    }
    let mut work: Vec<usize> = (0..n).rev().collect();
    let mut queued = vec![true; n];
    while let Some(i) = work.pop() {
        queued[i] = false;
        let out: Vec<u64> = (0..words).map(|w| inn[i][w] & !kill[i][w] | gen[i][w]).collect();
        for s in f.blocks[i].t.succs() {
            let mut ch = false;
            for w in 0..words {
                let v = inn[s][w] | out[w];
                ch |= v != inn[s][w];
                inn[s][w] = v;
            }
            if ch && !queued[s] {
                queued[s] = true;
                work.push(s);
            }
        }
    }
    let mut uf: Vec<usize> = (0..nd).collect();
    fn find(u: &mut [usize], mut x: usize) -> usize {
        while u[x] != x {
            u[x] = u[u[x]];
            x = u[x];
        }
        x
    }
    // First pass: unions. Second: rename.
    for rename in [false, true] {
        for bi in 0..n {
            let mut cur: HashMap<Var, usize> = HashMap::new();
            let look = |v: Var, cur: &HashMap<Var, usize>, uf: &mut Vec<usize>| -> usize {
                if let Some(d) = cur.get(&v) {
                    return find(uf, *d);
                }
                let mut root = None;
                for &d in &by_var[&v] {
                    if inn[bi][d / 64] >> (d % 64) & 1 != 0 {
                        let r = find(uf, d);
                        match root {
                            None => root = Some(r),
                            Some(x) if x != r => {
                                uf[r] = x;
                            }
                            _ => {}
                        }
                    }
                }
                let r = root.unwrap_or(entry[&v]);
                find(uf, r)
            };
            let ns = f.blocks[bi].s.len();
            for si in 0..ns {
                let mut s = std::mem::replace(&mut f.blocks[bi].s[si], S::Asm(String::new()));
                for e in s.exprs_mut() {
                    e.rewrite(&mut |e| {
                        if let E::V(v) = e {
                            let r = look(*v, &cur, &mut uf);
                            if rename {
                                *v = WEB + r as u32;
                            }
                        }
                    });
                }
                match &mut s {
                    S::Set(v, _) => {
                        let d = at[&(bi, si, 0)];
                        cur.insert(*v, d);
                        if rename {
                            *v = WEB + find(&mut uf, d) as u32;
                        }
                    }
                    S::Call(c) => {
                        for (k, r) in c.rets.iter_mut().enumerate() {
                            let d = at[&(bi, si, k)];
                            cur.insert(r.1, d);
                            if rename {
                                r.1 = WEB + find(&mut uf, d) as u32;
                            }
                        }
                    }
                    _ => {}
                }
                f.blocks[bi].s[si] = s;
            }
            let mut t = std::mem::replace(&mut f.blocks[bi].t, T::Stop);
            for e in t.exprs_mut() {
                e.rewrite(&mut |e| {
                    if let E::V(v) = e {
                        let r = look(*v, &cur, &mut uf);
                        if rename {
                            *v = WEB + r as u32;
                        }
                    }
                });
            }
            f.blocks[bi].t = t;
        }
    }
    let wide: HashSet<Var> = (0..nd).filter(|d| f.wide.contains(&defs[*d].var)).map(|d| WEB + find(&mut uf, d) as u32).collect();
    f.wide = wide;
    let mut vars = Vars::default();
    for (v, d) in &entry {
        let w = WEB + find(&mut uf, *d) as u32;
        if *v < 16 && f.uses >> v & 1 != 0 {
            vars.params.insert(w, Role::Reg(*v as u8));
        } else if (PARAM_STK..PARAM_STK + 64).contains(v) {
            vars.params.insert(w, Role::Stack(*v - PARAM_STK));
        } else {
            vars.undef.insert(w);
        }
    }
    vars
}

fn counts(f: &Func) -> (HashMap<Var, u32>, HashMap<Var, u32>) {
    let (mut d, mut u): (HashMap<Var, u32>, HashMap<Var, u32>) = Default::default();
    for b in &f.blocks {
        for s in &b.s {
            match s {
                S::Set(v, _) => *d.entry(*v).or_default() += 1,
                S::Call(c) => c.rets.iter().for_each(|r| *d.entry(r.1).or_default() += 1),
                _ => {}
            }
            for e in s.exprs() {
                e.vars(&mut |v| *u.entry(v).or_default() += 1);
            }
        }
        for e in b.t.exprs() {
            e.vars(&mut |v| *u.entry(v).or_default() += 1);
        }
    }
    (d, u)
}

fn hw(e: &E) -> bool {
    let mut h = false;
    e.walk(&mut |e| {
        if let E::Load(_, _, a) = e {
            let mut base = &**a;
            while let E::Bin(Op::Add, x, k) = base {
                base = if matches!(**k, E::C(_)) && !matches!(**x, E::C(_)) { x } else { k };
                if let E::C(_) = **k {
                    h |= matches!(**k, E::C(c) if (0xF0_0000..0x110_0000).contains(&c));
                }
            }
            h |= matches!(base, E::C(c) if (0xF0_0000..0x110_0000).contains(c));
        }
    });
    h
}

fn subst(e: &mut E, v: Var, by: &E) {
    e.rewrite(&mut |e| {
        if *e == E::V(v) {
            *e = by.clone()
        }
    });
}

/// Propagation, folding and dead code, to a fixed point.
pub fn clean(f: &mut Func, vars: &Vars) {
    for _ in 0..14 {
        let mut ch = false;
        for b in &mut f.blocks {
            for s in &mut b.s {
                s.exprs_mut().into_iter().for_each(fold);
            }
            b.t.exprs_mut().into_iter().for_each(fold);
            if let T::If(E::C(c), x, y) = &b.t {
                b.t = T::Jump(if *c != 0 { *x } else { *y });
                ch = true;
            }
        }
        let (d, u) = counts(f);
        let single = |v: Var| d.get(&v) == Some(&1) && !vars.params.contains_key(&v) && !vars.undef.contains(&v);
        let fixed = |v: Var| single(v) || (d.get(&v).is_none() && vars.params.contains_key(&v));
        // Constants and copies of variables that never change.
        let mut map: HashMap<Var, E> = HashMap::new();
        for b in &f.blocks {
            for s in &b.s {
                if let S::Set(v, e) = s {
                    if single(*v) {
                        match e {
                            E::C(_) | E::Frame(_) => {
                                map.insert(*v, e.clone());
                            }
                            E::V(x) if x != v && fixed(*x) && f.wide.contains(x) == f.wide.contains(v) => {
                                map.insert(*v, e.clone());
                            }
                            _ => {}
                        }
                    }
                }
            }
        }
        if !map.is_empty() {
            let resolve = |v: Var| -> Option<E> {
                let mut e = map.get(&v)?.clone();
                for _ in 0..64 {
                    match &e {
                        E::V(x) if map.contains_key(x) => e = map[x].clone(),
                        _ => break,
                    }
                }
                Some(e)
            };
            for b in &mut f.blocks {
                for s in &mut b.s {
                    for e in s.exprs_mut() {
                        e.rewrite(&mut |e| {
                            if let E::V(v) = e {
                                if let Some(n) = resolve(*v) {
                                    *e = n;
                                    ch = true;
                                }
                            }
                        });
                    }
                }
                for e in b.t.exprs_mut() {
                    e.rewrite(&mut |e| {
                        if let E::V(v) = e {
                            if let Some(n) = resolve(*v) {
                                *e = n;
                                ch = true;
                            }
                        }
                    });
                }
            }
        }
        let (d, u2) = if ch { counts(f) } else { (d, u) };
        let u = u2;
        // Forward substitution inside a block.
        for b in &mut f.blocks {
            let mut i = 0;
            while i < b.s.len() {
                let S::Set(v, e) = &b.s[i] else {
                    i += 1;
                    continue;
                };
                let v = *v;
                if d.get(&v) != Some(&1) || u.get(&v) != Some(&1) || vars.params.contains_key(&v) || vars.undef.contains(&v) || e.size() > 40 || hw(e) {
                    i += 1;
                    continue;
                }
                let e = e.clone();
                let loads = e.has_load();
                let mut deps = HashSet::new();
                e.vars(&mut |x| {
                    deps.insert(x);
                });
                let uses = |x: &E| {
                    let mut h = false;
                    x.vars(&mut |y| h |= y == v);
                    h
                };
                let mut done = false;
                let mut j = i + 1;
                while j < b.s.len() {
                    if b.s[j].exprs().into_iter().any(uses) {
                        for x in b.s[j].exprs_mut() {
                            subst(x, v, &e);
                            fold(x);
                        }
                        done = true;
                        break;
                    }
                    let stop = match &b.s[j] {
                        S::Set(x, _) => deps.contains(x),
                        S::Store(..) => loads,
                        S::Call(c) => loads || c.rets.iter().any(|r| deps.contains(&r.1)),
                        S::Asm(_) => loads,
                        _ => true,
                    };
                    if stop {
                        break;
                    }
                    j += 1;
                }
                if !done && j == b.s.len() && b.t.exprs().into_iter().any(uses) {
                    for x in b.t.exprs_mut() {
                        subst(x, v, &e);
                        fold(x);
                    }
                    done = true;
                }
                if done {
                    b.s.remove(i);
                    ch = true;
                } else {
                    i += 1;
                }
            }
        }
        // Dead assignments.
        let (_, u) = counts(f);
        for b in &mut f.blocks {
            let n = b.s.len();
            b.s.retain(|s| match s {
                S::Set(v, e) => u.contains_key(v) || hw(e),
                _ => true,
            });
            ch |= n != b.s.len();
            for s in &mut b.s {
                if let S::Call(c) = s {
                    c.rets.retain(|r| u.contains_key(&r.1));
                }
                if let S::Set(v, e) = s {
                    if *e == E::V(*v) {
                        *s = S::Asm("nop".into());
                    }
                }
            }
            b.s.retain(|s| *s != S::Asm("nop".into()));
        }
        if !ch {
            break;
        }
    }
}

/// Remove blocks nothing leads to.
pub fn unreachable(f: &mut Func) {
    let n = f.blocks.len();
    let mut seen = vec![false; n];
    let mut st = vec![0];
    while let Some(i) = st.pop() {
        if !std::mem::replace(&mut seen[i], true) {
            st.extend(f.blocks[i].t.succs());
        }
    }
    drop_unseen(f, &seen);
}

fn drop_unseen(f: &mut Func, seen: &[bool]) {
    let n = f.blocks.len();
    let mut idx = vec![0; n];
    let mut k = 0;
    for i in 0..n {
        idx[i] = k;
        k += seen[i] as usize;
    }
    let mut i = 0;
    f.blocks.retain(|_| {
        i += 1;
        seen[i - 1]
    });
    for b in &mut f.blocks {
        match &mut b.t {
            T::Jump(a) => *a = idx[*a],
            T::If(_, a, c) => {
                *a = idx[*a];
                *c = idx[*c];
            }
            T::Switch(_, v) => v.iter_mut().for_each(|a| *a = idx[*a]),
            _ => {}
        }
    }
}

/// Drop empty pass-through blocks and unreachable ones; merge straight lines.
pub fn tidy(f: &mut Func) {
    loop {
        let n = f.blocks.len();
        // Jumps to empty jumps.
        let fwd: Vec<usize> = (0..n)
            .map(|i| {
                let (mut x, mut k) = (i, 0);
                while let (true, T::Jump(t)) = (f.blocks[x].s.is_empty(), &f.blocks[x].t) {
                    if *t == x || k > n {
                        break;
                    }
                    x = *t;
                    k += 1;
                }
                x
            })
            .collect();
        for b in &mut f.blocks {
            match &mut b.t {
                T::Jump(a) => *a = fwd[*a],
                T::If(_, a, c) => {
                    *a = fwd[*a];
                    *c = fwd[*c];
                    if a == c {
                        b.t = T::Jump(*a);
                    }
                }
                T::Switch(_, v) => v.iter_mut().for_each(|a| *a = fwd[*a]),
                _ => {}
            }
        }
        let mut seen = vec![false; n];
        let mut st = vec![0];
        while let Some(i) = st.pop() {
            if !std::mem::replace(&mut seen[i], true) {
                st.extend(f.blocks[i].t.succs());
            }
        }
        let preds = f.preds();
        let mut merged = false;
        for i in 0..n {
            if !seen[i] {
                continue;
            }
            #[allow(clippy::never_loop)]
            while let T::Jump(t) = f.blocks[i].t {
                let np = preds[t].iter().filter(|p| seen[**p]).count();
                if t == i || t == 0 || np != 1 || !seen[t] {
                    break;
                }
                let b = std::mem::replace(&mut f.blocks[t], Block { pc: 0, s: vec![], t: T::Stop });
                f.blocks[i].s.extend(b.s);
                f.blocks[i].t = b.t;
                seen[t] = false;
                merged = true;
                // The predecessor lists are stale now.
                break;
            }
            if merged {
                break;
            }
        }
        if seen.iter().all(|x| *x) {
            break;
        }
        drop_unseen(f, &seen);
    }
}

/// All of it. `rets` gives the result registers of a call's target.
pub fn run(f: &mut Func, rets: &dyn Fn(&CallS) -> Vec<u8>) -> Vars {
    for b in &mut f.blocks {
        for s in &mut b.s {
            s.exprs_mut().into_iter().for_each(fold);
        }
        b.t.exprs_mut().into_iter().for_each(fold);
    }
    slots(f);
    wide_results(f, rets);
    let vars = webs(f);
    clean(f, &vars);
    tidy(f);
    clean(f, &vars);
    // `if (a) { if (b) X } ` with a shared else.
    for _ in 0..200 {
        if !short_circuit(f) {
            break;
        }
        tidy(f);
    }
    clean(f, &vars);
    vars
}

fn short_circuit(f: &mut Func) -> bool {
    let preds = f.preds();
    for i in 0..f.blocks.len() {
        let T::If(c, a, b) = f.blocks[i].t.clone() else { continue };
        for (x, other, neg) in [(a, b, false), (b, a, true)] {
            if x == i || x == 0 || preds[x].len() != 1 || !f.blocks[x].s.is_empty() {
                continue;
            }
            let T::If(c2, p, q) = f.blocks[x].t.clone() else { continue };
            if c2.size() + c.size() > 60 {
                continue;
            }
            // i: if (c) goto x else other; x: if (c2) p else q
            let cx = if neg { negate(c.clone()) } else { c.clone() };
            if q == other && p != other {
                f.blocks[i].t = T::If(E::Bin(Op::LAnd, Box::new(cx), Box::new(c2)), p, q);
                return true;
            }
            if p == other && q != other {
                f.blocks[i].t = T::If(E::Bin(Op::LAnd, Box::new(cx), Box::new(negate(c2))), q, p);
                return true;
            }
        }
    }
    false
}
