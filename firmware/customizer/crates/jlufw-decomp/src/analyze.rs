//! Whole-program facts: the compiler used interprocedural register allocation, so which registers
//! a function takes, spoils and returns has to be worked out from all of its callers and callees.

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::e::*;

pub const FLAGS: u32 = 1 << CARRY | 1 << ZERO | 1 << OVER | 1 << NEG;
pub const REGS: u32 = 0xFFFF;

pub struct Program<'a> {
    pub funcs: BTreeMap<u32, Func>,
    /// Functions whose address is used as a value: they follow the standard convention.
    pub taken: HashSet<u32>,
    /// Arguments of ROM functions, where known.
    pub rom: HashMap<u32, u32>,
    pub cstr: &'a dyn Fn(u32) -> Option<String>,
}

fn mask(e: &E, m: &mut u32) {
    e.vars(&mut |v| {
        if v < 32 {
            *m |= 1 << v
        }
    });
}

/// Values the format string consumes, in words.
pub fn format_words(f: &str) -> u32 {
    let b = f.as_bytes();
    let (mut n, mut i) = (0, 0);
    while i < b.len() {
        if b[i] != b'%' {
            i += 1;
            continue;
        }
        i += 1;
        let mut ll = 0;
        while i < b.len() && !(b[i].is_ascii_alphabetic() && !matches!(b[i], b'l' | b'h')) && b[i] != b'%' {
            match b[i] {
                b'*' => n += 1,
                b'l' => ll += 1,
                _ => {}
            }
            i += 1;
        }
        match b.get(i) {
            Some(b'f' | b'g' | b'e' | b'F' | b'G' | b'E') => n += 2,
            Some(b'%') | None => {}
            _ if ll >= 2 => n += 2,
            _ => n += 1,
        }
        i += 1;
    }
    n
}

pub fn fold_const(e: &E, env: &dyn Fn(Var) -> Option<u32>) -> Option<u32> {
    Some(match e {
        E::C(c) => *c,
        E::V(v) => env(*v)?,
        E::Bin(op, a, b) => {
            let (a, b) = (fold_const(a, env)?, fold_const(b, env)?);
            crate::simplify::eval(*op, a, b)?
        }
        E::Lo(a) => match &**a {
            E::Pair(_, l) => fold_const(l, env)?,
            _ => return None,
        },
        _ => return None,
    })
}

impl Program<'_> {
    fn clobber(&self, c: &CallS) -> u32 {
        match &c.tgt {
            Tgt::Addr(a) => self.funcs.get(a).map_or(0xF, |f| f.clobber),
            _ => 0xF,
        }
    }
    fn known(&self, c: &CallS) -> Option<&Func> {
        match &c.tgt {
            Tgt::Addr(a) => self.funcs.get(a),
            _ => None,
        }
    }

    /// Functions that never come back: what follows a call to one is not reached.
    fn noreturn(&mut self) {
        let mut no: HashSet<u32> = HashSet::new();
        loop {
            let mut ch = false;
            for (a, f) in self.funcs.iter_mut() {
                for b in &mut f.blocks {
                    let cut = b.s.iter().position(|s| matches!(s, S::Call(CallS { tgt: Tgt::Addr(t), .. }) if no.contains(t)));
                    if let Some(i) = cut {
                        if b.t != T::Stop {
                            b.s.truncate(i + 1);
                            b.t = T::Stop;
                            ch = true;
                        }
                    }
                }
                if no.contains(a) {
                    continue;
                }
                let mut seen = vec![false; f.blocks.len()];
                let mut st = vec![0];
                let mut ret = false;
                while let Some(i) = st.pop() {
                    if !std::mem::replace(&mut seen[i], true) {
                        ret |= matches!(f.blocks[i].t, T::Ret(_));
                        st.extend(f.blocks[i].t.succs());
                    }
                }
                if !ret {
                    no.insert(*a);
                    ch = true;
                }
            }
            if !ch {
                break;
            }
        }
        for f in self.funcs.values_mut() {
            crate::simplify::unreachable(f);
        }
    }

    pub fn run(&mut self) {
        self.noreturn();
        // Saved registers, incoming stack words, variadic functions.
        for f in self.funcs.values_mut() {
            let (mut save, mut rest): (HashMap<u8, HashSet<i32>>, HashMap<u8, HashSet<i32>>) = Default::default();
            for b in &f.blocks {
                for s in &b.s {
                    match s {
                        S::Save(r, o) => {
                            save.entry(*r).or_default().insert(*o);
                        }
                        S::Restore(r, o) => {
                            rest.entry(*r).or_default().insert(*o);
                        }
                        _ => {}
                    }
                }
            }
            let returns = f.blocks.iter().any(|b| matches!(b.t, T::Ret(_)));
            f.saved = 0;
            for (r, o) in &save {
                let ok = match rest.get(r) {
                    Some(x) => x == o,
                    None => !returns,
                };
                if ok {
                    f.saved |= 1 << r;
                }
            }
            let saved = f.saved;
            let mut pos_escape = false;
            let mut spilled: HashMap<i32, u8> = HashMap::new();
            let mut va = 4u8;
            let mut nstk = 0;
            for b in &mut f.blocks {
                for s in &mut b.s {
                    match s {
                        S::Save(r, o) if saved >> *r & 1 == 0 => {
                            if *r < 4 && *o == -4 * (4 - *r as i32) {
                                spilled.insert(*o, *r);
                            }
                            *s = S::Store(W::W, E::Frame(*o), E::V(*r as Var));
                        }
                        S::Restore(r, o) if saved >> *r & 1 == 0 => {
                            *s = S::Set(*r as Var, E::load(W::W, false, E::Frame(*o)));
                        }
                        _ => {}
                    }
                }
                let mut look = |e: &E| frame_uses(e, &mut |o, direct| {
                    // The argument registers were stored next to the incoming stack.
                    if let (Some(r), None) = (spilled.get(&o), direct) {
                        va = va.min(*r);
                        pos_escape = true;
                    }
                    if o >= 0 {
                        match direct {
                            Some((W::W, _)) => nstk = nstk.max(o as u32 / 4 + 1),
                            Some((W::D, _)) => nstk = nstk.max(o as u32 / 4 + 2),
                            _ => pos_escape = true,
                        }
                    }
                });
                for s in &b.s {
                    if let S::Store(w, a, v) = s {
                        if let E::Frame(o) = a {
                            if *o >= 0 && *w != W::W {
                                look(a);
                            } else if *o >= 0 {
                                look(&E::load(W::W, false, a.clone()));
                            }
                        } else {
                            look(a);
                        }
                        look(v);
                    } else {
                        s.exprs().into_iter().for_each(&mut look);
                    }
                }
                b.t.exprs().into_iter().for_each(&mut look);
            }
            f.varargs = pos_escape;
            f.va = va;
            f.nstk = if pos_escape { 0 } else { nstk };
            f.clobber = 0;
        }
        // Tail calls forward the incoming stack words.
        loop {
            let mut ch = false;
            let n: HashMap<u32, u32> = self.funcs.iter().map(|(a, f)| (*a, f.nstk)).collect();
            for f in self.funcs.values_mut() {
                if f.varargs {
                    continue;
                }
                for b in &f.blocks {
                    for s in &b.s {
                        if let S::Call(CallS { tgt: Tgt::Addr(a), tail: true, sp, .. }) = s {
                            let k = (n.get(a).copied().unwrap_or(0) as i32 + sp / 4).max(0) as u32;
                            if k > f.nstk && *sp == 0 {
                                f.nstk = k;
                                ch = true;
                            }
                        }
                    }
                }
            }
            if !ch {
                break;
            }
        }
        // Spoiled registers.
        loop {
            let mut ch = false;
            let keys: Vec<u32> = self.funcs.keys().copied().collect();
            for k in keys {
                let f = &self.funcs[&k];
                let (mut m, mut t) = (0u32, 0u32);
                for b in &f.blocks {
                    for s in &b.s {
                        match s {
                            S::Set(v, _) if *v < 16 => m |= 1 << v,
                            S::Call(c) if c.tail => t |= self.clobber(c),
                            S::Call(c) => m |= self.clobber(c),
                            _ => {}
                        }
                    }
                }
                let m = m & !f.saved | t;
                if m != f.clobber {
                    self.funcs.get_mut(&k).unwrap().clobber = m;
                    ch = true;
                }
            }
            if !ch {
                break;
            }
        }
        for (a, f) in self.funcs.iter_mut() {
            let _ = a;
            f.rets = vec![];
        }
        // Arguments and results.
        let mut rounds = 0;
        loop {
            rounds += 1;
            let mut ch = false;
            let keys: Vec<u32> = self.funcs.keys().copied().collect();
            let mut more: HashMap<u32, (u32, u32, u32)> = HashMap::new();
            for k in keys {
                let mut f = self.funcs[&k].clone();
                let old = f.uses;
                self.freshness(&mut f);
                let live = self.liveness(&mut f, &mut more);
                // Arguments travel in r0-r3 and results in r0-r1; a callee-saved register read
                // before it is set is an uninitialised local.
                f.raw_uses = live & REGS;
                f.uses = live & 0xF;
                if self.taken.contains(&k) && f.sets_r0 && !f.rets.contains(&0) {
                    f.rets.insert(0, 0);
                    ch = true;
                }
                ch |= f.uses != old;
                self.funcs.insert(k, f);
            }
            for (a, (m, with1, sites)) in more {
                // A second half that most callers ignore is a register left over.
                let m = if with1 * 2 < sites { m & 1 } else { m };
                if let Some(f) = self.funcs.get_mut(&a) {
                    let mut r: u32 = f.rets.iter().map(|r| 1u32 << r).sum();
                    // Both halves of a 64-bit result, or neither.
                    let m = if m & f.can & 2 != 0 { 3 } else { m & f.can & 1 };
                    if r | m != r {
                        r |= m;
                        f.rets = (0..16).filter(|i| r >> i & 1 != 0).collect();
                        ch = true;
                    }
                }
            }
            if !ch || rounds > 60 {
                break;
            }
        }
        // Fill in the calls.
        let keys: Vec<u32> = self.funcs.keys().copied().collect();
        for k in keys {
            let mut f = self.funcs[&k].clone();
            let after = self.call_lives(&f);
            for (bi, b) in f.blocks.iter_mut().enumerate() {
                let mut tail = None;
                let mut undef: Vec<(usize, Vec<Var>)> = Vec::new();
                for (si, s) in b.s.iter_mut().enumerate() {
                    if let S::Call(c) = s {
                        if let Some(g) = self.known(c).filter(|g| !g.varargs) {
                            c.regs = (0..16).filter(|r| g.uses >> r & 1 != 0).collect();
                            c.nstk = g.nstk;
                        }
                        c.clobber = self.clobber(c);
                        let live = after[&(bi, si)];
                        let m = match self.known(c) {
                            Some(g) => g.rets.iter().map(|r| 1u32 << r).sum::<u32>() & live,
                            None => live & c.clobber & 3,
                        };
                        c.rets = (0..16).filter(|r| m >> r & 1 != 0).map(|r| (r, r as Var)).collect();
                        let lost = live & c.clobber & 0xFFFF & !m;
                        if lost != 0 && !c.tail {
                            undef.push((si, (0..16).filter(|r| lost >> r & 1 != 0).collect()));
                        }
                        c.args = c.regs.iter().map(|r| E::V(*r as Var)).collect();
                        for i in 0..c.nstk {
                            c.args.push(E::load(W::W, false, E::Frame(c.sp + 4 * i as i32)));
                        }
                        if c.tail {
                            tail = Some(());
                        }
                    }
                }
                let _ = tail;
                for (si, v) in undef.into_iter().rev() {
                    for r in v {
                        b.s.insert(si + 1, S::Set(r, E::Func("UNDEF", vec![E::C(r)])));
                    }
                }
                if let T::Ret(v) = &mut b.t {
                    *v = f.rets.iter().map(|r| E::V(*r as Var)).collect();
                }
                b.s.retain(|s| !matches!(s, S::Save(..) | S::Restore(..)));
            }
            self.funcs.insert(k, f);
        }
    }

    /// Argument registers of calls whose target is unknown, and of variadic ones.
    fn freshness(&self, f: &mut Func) {
        let n = f.blocks.len();
        // Registers assigned since entry or the last call, and known constants.
        // Bits 0-15: assigned; 16-31: spoiled by a call since; 32-33: left there by code that is
        // not in the program, which may be a result.
        type St = (u64, [Option<u32>; 16]);
        let mut r0 = true;
        let (mut can0, mut can1) = (false, true);
        // r1: set on some path; returned as it came on some path; read as it came.
        let (mut some1, mut untouched1, mut own1) = (false, false, false);
        let mut inp: Vec<Option<St>> = vec![None; n];
        inp[0] = Some((0, [None; 16]));
        let mut work = vec![0usize];
        let mut done: HashMap<(usize, usize), (Vec<u8>, u32)> = HashMap::new();
        let mut visits = vec![0u32; n];
        while let Some(i) = work.pop() {
            visits[i] += 1;
            let (mut fr, mut k) = inp[i].unwrap();
            let mut consts: HashMap<Var, u32> = HashMap::new();
            let mut stored: HashSet<i32> = HashSet::new();
            for (si, s) in f.blocks[i].s.iter().enumerate() {
                if fr & (1 << 1 | 1 << 17) == 0 && !matches!(s, S::Call(_)) {
                    let mut m = 0;
                    s.exprs().iter().for_each(|e| mask(e, &mut m));
                    own1 |= m & 2 != 0;
                }
                match s {
                    S::Set(v, e) => {
                        let c = fold_const(e, &|v| if v < 16 { k[v as usize] } else { consts.get(&v).copied() });
                        if *v < 16 {
                            fr |= 1 << v;
                            fr &= !(1 << (16 + v));
                            if *v < 2 {
                                fr &= !(1 << (32 + v));
                            }
                            k[*v as usize] = c;
                        } else if let Some(c) = c {
                            consts.insert(*v, c);
                        } else {
                            consts.remove(v);
                        }
                    }
                    S::Store(W::W, E::Frame(o), _) => {
                        stored.insert(*o);
                    }
                    S::Store(W::D, E::Frame(o), _) => {
                        stored.insert(*o);
                        stored.insert(*o + 4);
                    }
                    S::Restore(r, _) => {
                        fr &= !(1 << r);
                        k[*r as usize] = None;
                    }
                    S::Call(c) => {
                        let g = self.known(c);
                        let va = g.is_some_and(|g| g.varargs) || matches!(c.tgt, Tgt::Addr(0x1FE00 | 0x1FE04));
                        if g.is_none() || va {
                            let mut regs = 0u32;
                            for r in 0..4u32 {
                                let pointer = matches!(&c.tgt, Tgt::Ind(E::V(v)) if *v == r);
                                if fr >> (16 + r) & 1 != 0 || pointer {
                                    break;
                                }
                                if fr >> r & 1 != 0 {
                                    regs = r + 1;
                                }
                            }
                            let mut nstk = 0i32;
                            if let Tgt::Addr(a) = c.tgt {
                                if let Some(n) = self.rom.get(&a) {
                                    regs = *n;
                                }
                            }
                            if va {
                                // The format is the last fixed parameter.
                                let from = g.map_or(if c.tgt == Tgt::Addr(0x1FE04) { 1 } else { 2 }, |g| g.va as u32).min(4);
                                let fixed: Vec<u8> = match g {
                                    Some(g) => (0..from as u8).filter(|r| g.raw_uses >> r & 1 != 0).collect(),
                                    None => (0..from as u8).collect(),
                                };
                                let fmt = from.checked_sub(1).and_then(|r| (self.cstr)(k[r as usize]?));
                                let words = match fmt {
                                    Some(s) => format_words(&s),
                                    None => {
                                        let mut w = (from..4).take_while(|r| fr >> r & 1 != 0).count() as u32;
                                        if from + w == 4 {
                                            while stored.contains(&(c.sp + 4 * nstk)) {
                                                nstk += 1;
                                                w += 1;
                                            }
                                        }
                                        w
                                    }
                                };
                                let last = (from + words).min(4);
                                let mut list = fixed;
                                list.extend(from as u8..last as u8);
                                done.insert((i, si), (list, (from + words).saturating_sub(4)));
                            } else {
                                done.insert((i, si), ((0..regs as u8).collect(), 0));
                            }
                        }
                        let cl = self.clobber(c);
                        fr &= !(cl as u64 & 0xFFFF);
                        fr |= (cl as u64 & 0xFFFF) << 16;
                        fr &= !(3 << 32);
                        // What a call may leave in r0/r1 is a possible result, whatever is known yet.
                        match g {
                            None => fr |= 3 << 32,
                            Some(g) => {
                                if cl & 1 != 0 {
                                    fr |= 1 << 32;
                                }
                                if cl & 2 != 0 && g.rets.contains(&1) {
                                    fr |= 1 << 33;
                                }
                            }
                        }
                        if let Some(g) = g {
                            if g.rets.contains(&0) {
                                fr = fr & !(1 << 16) | 1;
                                if g.rets.contains(&1) {
                                    fr = fr & !(2 << 16) | 2;
                                }
                            }
                        }
                        for (r, v) in k.iter_mut().enumerate() {
                            if cl >> r & 1 != 0 {
                                *v = None;
                            }
                        }
                        stored.clear();
                    }
                    _ => {}
                }
            }
            if matches!(f.blocks[i].t, T::Ret(_)) {
                r0 &= fr & 1 != 0;
                can0 |= fr >> 16 & 1 == 0 || fr >> 32 & 1 != 0;
                let set = fr >> 1 & 1 != 0 || fr >> 33 & 1 != 0;
                let spoiled = fr >> 17 & 1 != 0 && fr >> 33 & 1 == 0;
                can1 &= !spoiled;
                some1 |= set;
                untouched1 |= !set && !spoiled;
            }
            for s in f.blocks[i].t.succs() {
                let new = match &inp[s] {
                    None => (fr, k),
                    Some((a, b)) => {
                        // Assigned on every path, spoiled on any.
                        let (a, fr) = (*a, fr);
                        let mut m = *b;
                        for r in 0..16 {
                            if m[r] != k[r] {
                                m[r] = None;
                            }
                        }
                        ((a & fr & 0xFFFF) | ((a | fr) & 0x3_FFFF_0000), m)
                    }
                };
                if inp[s] != Some(new) && visits[s] < 200 {
                    inp[s] = Some(new);
                    work.push(s);
                }
            }
        }
        let can1 = can1 && some1 && (!untouched1 || own1);
        f.can = can0 as u32 | (can0 && can1) as u32 * 3;
        f.sets_r0 = r0 && f.blocks.iter().any(|b| matches!(b.t, T::Ret(_)));
        for ((i, si), (regs, nstk)) in done {
            if let S::Call(c) = &mut f.blocks[i].s[si] {
                c.regs = regs;
                c.nstk = nstk;
            }
        }
    }

    fn call_uses(&self, c: &CallS) -> u32 {
        match self.known(c) {
            Some(g) if !g.varargs => g.uses,
            _ => c.regs.iter().map(|r| 1u32 << r).sum(),
        }
    }

    fn step_back(&self, s: &S, live: &mut u32) {
        match s {
            S::Set(v, e) => {
                if *v < 32 {
                    *live &= !(1 << v);
                }
                mask(e, live);
            }
            S::Store(_, a, v) => {
                mask(a, live);
                mask(v, live);
            }
            S::Restore(r, _) => *live &= !(1 << r),
            S::Call(c) => {
                *live &= !(self.clobber(c) | FLAGS);
                *live |= self.call_uses(c);
                if let Tgt::Ind(e) = &c.tgt {
                    mask(e, live);
                }
            }
            _ => {}
        }
    }

    fn block_ins(&self, f: &Func) -> Vec<u32> {
        let n = f.blocks.len();
        let preds = f.preds();
        let ret: u32 = f.rets.iter().map(|r| 1u32 << r).sum();
        let mut inn = vec![0u32; n];
        let mut work: Vec<usize> = (0..n).collect();
        while let Some(i) = work.pop() {
            let mut live = self.out(f, i, &inn, ret);
            for s in f.blocks[i].s.iter().rev() {
                self.step_back(s, &mut live);
            }
            if live != inn[i] {
                inn[i] = live;
                work.extend(preds[i].iter());
            }
        }
        inn
    }

    fn out(&self, f: &Func, i: usize, inn: &[u32], ret: u32) -> u32 {
        let b = &f.blocks[i];
        let mut live = b.t.succs().iter().fold(0, |m, s| m | inn[*s]);
        if matches!(b.t, T::Ret(_)) {
            live |= ret;
        }
        b.t.exprs().iter().for_each(|e| mask(e, &mut live));
        live
    }

    fn liveness(&self, f: &mut Func, more: &mut HashMap<u32, (u32, u32, u32)>) -> u32 {
        let inn = self.block_ins(f);
        let ret: u32 = f.rets.iter().map(|r| 1u32 << r).sum();
        for i in 0..f.blocks.len() {
            let mut live = self.out(f, i, &inn, ret);
            for s in f.blocks[i].s.iter().rev() {
                if let S::Call(CallS { tgt: Tgt::Addr(a), .. }) = s {
                    if let S::Call(c) = s {
                        // A recursive call is not in the map while `f` is being processed.
                        let cl = if *a == f.entry { f.clobber } else { self.clobber(c) };
                        if std::env::var("DBG").is_ok() {
                            let m = live & cl & REGS & !1 & !self.funcs.get(a).map_or(0, |g| g.rets.iter().map(|r| 1u32 << r).sum());
                            if m != 0 {
                                eprintln!("{a:x} must return {m:x}: {:x} in {:x} rets {:?}", c.at, f.entry, f.rets);
                            }
                        }
                        let e = more.entry(*a).or_default();
                        e.0 |= live & cl & 3;
                        e.1 += live >> 1 & 1;
                        e.2 += (live & cl & 3 != 0) as u32;
                    }
                }
                self.step_back(s, &mut live);
            }
        }
        inn[0]
    }

    /// Debugging: why does `a` take register `r`?
    pub fn trace(&self, a: u32, r: u32) {
        let (mut a, mut seen) = (a, HashSet::new());
        while seen.insert(a) {
            let Some(f) = self.funcs.get(&a) else { return };
            let mut st = vec![0usize];
            let mut vis = HashSet::new();
            let mut next = None;
            'o: while let Some(b) = st.pop() {
                if !vis.insert(b) {
                    continue;
                }
                let mut dead = false;
                for s in &f.blocks[b].s {
                    let mut m = 0;
                    s.exprs().iter().for_each(|e| mask(e, &mut m));
                    if m >> r & 1 != 0 {
                        println!("{a:x}: own use in block {:x}: {s:x?}", f.blocks[b].pc);
                        break 'o;
                    }
                    if let S::Call(c) = s {
                        if self.call_uses(c) >> r & 1 != 0 {
                            println!("{a:x}: call {:x} to {:x?}", c.at, c.tgt);
                            if let Tgt::Addr(t) = c.tgt {
                                next = Some(t);
                            }
                            break 'o;
                        }
                        if self.clobber(c) >> r & 1 != 0 {
                            dead = true;
                        }
                    }
                    if matches!(s, S::Set(v, _) if *v == r) {
                        dead = true;
                    }
                    if dead {
                        break;
                    }
                }
                if !dead {
                    let mut m = 0;
                    f.blocks[b].t.exprs().iter().for_each(|e| mask(e, &mut m));
                    if m >> r & 1 != 0 {
                        println!("{a:x}: branch or return in {:x}: {:x?}", f.blocks[b].pc, f.blocks[b].t);
                        break;
                    }
                    st.extend(f.blocks[b].t.succs());
                }
            }
            match next {
                Some(t) => a = t,
                None => return,
            }
        }
    }

    /// Registers live right after each call.
    fn call_lives(&self, f: &Func) -> HashMap<(usize, usize), u32> {
        let inn = self.block_ins(f);
        let ret: u32 = f.rets.iter().map(|r| 1u32 << r).sum();
        let mut m = HashMap::new();
        for i in 0..f.blocks.len() {
            let mut live = self.out(f, i, &inn, ret);
            for (si, s) in f.blocks[i].s.iter().enumerate().rev() {
                if matches!(s, S::Call(_)) {
                    m.insert((i, si), live);
                }
                self.step_back(s, &mut live);
            }
        }
        m
    }
}

/// Every mention of the frame: offset, and width when it is the whole address of an access.
pub fn frame_uses(e: &E, f: &mut dyn FnMut(i32, Option<(W, bool)>)) {
    match e {
        E::Load(w, s, a) => match &**a {
            E::Frame(o) => f(*o, Some((*w, *s))),
            a => frame_uses(a, f),
        },
        E::Frame(o) => f(*o, None),
        e => e.kids().into_iter().for_each(|k| frame_uses(k, f)),
    }
}
