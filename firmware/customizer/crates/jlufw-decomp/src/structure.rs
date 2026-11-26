//! Control flow graph to nested statements, over the dominator tree.

use std::collections::{HashMap, HashSet};

use crate::e::*;
use crate::simplify::negate;

#[derive(Clone, Debug, PartialEq)]
pub enum A {
    S(S),
    If(E, Vec<A>, Vec<A>),
    Loop(Vec<A>),
    While(E, Vec<A>),
    DoWhile(Vec<A>, E),
    /// Cases sharing a body; `None` is unreachable here.
    Switch(E, Vec<(Vec<u32>, Vec<A>)>),
    Goto(usize),
    Label(usize),
    Break,
    Continue,
    Ret(Vec<E>),
    Stop,
}

struct G<'a> {
    f: &'a Func,
    idom: Vec<usize>,
    rpo: Vec<usize>,
    header: HashSet<usize>,
    body: HashMap<usize, HashSet<usize>>,
    /// Blocks placed after another one (or after its loop) instead of inline.
    inner: HashMap<usize, Vec<usize>>,
    after: HashMap<usize, Vec<usize>>,
    placed: HashSet<usize>,
    used: HashSet<usize>,
}

#[derive(Clone, Copy)]
struct Cx {
    /// Where control goes when the emitted code falls off its end.
    follow: Option<usize>,
    /// Innermost loop: header and the block after it. Switches hide `break`.
    lh: Option<usize>,
    lf: Option<usize>,
    in_switch: bool,
}

pub fn structure(f: &Func) -> Vec<A> {
    let n = f.blocks.len();
    let succ: Vec<Vec<usize>> = f.blocks.iter().map(|b| b.t.succs()).collect();
    // Reverse postorder.
    let mut post = Vec::new();
    let mut seen = vec![false; n];
    let mut st = vec![(0usize, 0usize)];
    seen[0] = true;
    while let Some((b, i)) = st.last_mut() {
        if let Some(&s) = succ[*b].get(*i) {
            *i += 1;
            if !seen[s] {
                seen[s] = true;
                st.push((s, 0));
            }
        } else {
            post.push(*b);
            st.pop();
        }
    }
    let order: Vec<usize> = post.iter().rev().copied().collect();
    let mut rpo = vec![usize::MAX; n];
    for (i, b) in order.iter().enumerate() {
        rpo[*b] = i;
    }
    let preds = f.preds();
    let mut idom = vec![usize::MAX; n];
    idom[0] = 0;
    loop {
        let mut ch = false;
        for &b in order.iter().skip(1) {
            let mut d = usize::MAX;
            for &p in &preds[b] {
                if idom[p] == usize::MAX {
                    continue;
                }
                d = if d == usize::MAX {
                    p
                } else {
                    let (mut x, mut y) = (d, p);
                    while x != y {
                        while rpo[x] > rpo[y] {
                            x = idom[x];
                        }
                        while rpo[y] > rpo[x] {
                            y = idom[y];
                        }
                    }
                    x
                };
            }
            if d != usize::MAX && idom[b] != d {
                idom[b] = d;
                ch = true;
            }
        }
        if !ch {
            break;
        }
    }
    let dom = |a: usize, mut b: usize| loop {
        if a == b {
            return true;
        }
        if b == 0 {
            return false;
        }
        b = idom[b];
    };
    let mut header = HashSet::new();
    let mut body: HashMap<usize, HashSet<usize>> = HashMap::new();
    for &b in &order {
        for &s in &succ[b] {
            if rpo[s] <= rpo[b] {
                if !dom(s, b) {
                    return flat(f, &order);
                }
                header.insert(s);
                let set = body.entry(s).or_insert_with(|| HashSet::from([s]));
                let mut w = vec![b];
                while let Some(x) = w.pop() {
                    if set.insert(x) {
                        w.extend(preds[x].iter().filter(|p| rpo[**p] != usize::MAX));
                    }
                }
            }
        }
    }
    // Placement.
    let mut inner: HashMap<usize, Vec<usize>> = HashMap::new();
    let mut after: HashMap<usize, Vec<usize>> = HashMap::new();
    let mut placed = HashSet::new();
    for &b in order.iter().skip(1) {
        let d = idom[b];
        // Outermost loop that holds the dominator but not the block.
        let exit = header
            .iter()
            .filter(|h| body[*h].contains(&d) && !body[*h].contains(&b) && dom(**h, b))
            .max_by_key(|h| body[*h].len());
        if let Some(&h) = exit {
            // Only when reached from inside by more than a tail, or it would leave the loop text.
            after.entry(h).or_default().push(b);
            placed.insert(b);
            continue;
        }
        let fw = preds[b].iter().filter(|p| rpo[**p] < rpo[b]).count();
        let sw = matches!(f.blocks[d].t, T::Switch(..));
        if fw > 1 {
            inner.entry(d).or_default().push(b);
            placed.insert(b);
        } else if sw && header.contains(&b) && false {
            inner.entry(d).or_default().push(b);
        }
    }
    for v in inner.values_mut().chain(after.values_mut()) {
        v.sort_by_key(|b| rpo[*b]);
    }
    let mut g = G { f, idom, rpo, header, body, inner, after, placed, used: HashSet::new() };
    let mut out = Vec::new();
    g.tree(0, Cx { follow: None, lh: None, lf: None, in_switch: false }, &mut out);
    let used = g.used.clone();
    prune(&mut out, &used);
    polish(&mut out);
    out
}

/// Irreducible graphs: one label per block.
fn flat(f: &Func, order: &[usize]) -> Vec<A> {
    let mut out = Vec::new();
    for (k, &b) in order.iter().enumerate() {
        out.push(A::Label(b));
        out.extend(f.blocks[b].s.iter().cloned().map(A::S));
        let next = order.get(k + 1).copied();
        let go = |t: usize| if Some(t) == next { vec![] } else { vec![A::Goto(t)] };
        match &f.blocks[b].t {
            T::Jump(t) => out.extend(go(*t)),
            T::If(c, x, y) => {
                if Some(*x) == next {
                    out.push(A::If(negate(c.clone()), vec![A::Goto(*y)], vec![]));
                } else {
                    out.push(A::If(c.clone(), vec![A::Goto(*x)], vec![]));
                    out.extend(go(*y));
                }
            }
            T::Switch(e, v) => out.push(A::Switch(
                e.clone(),
                v.iter().enumerate().map(|(i, t)| (vec![i as u32], vec![A::Goto(*t)])).collect(),
            )),
            T::Ret(v) => out.push(A::Ret(v.clone())),
            T::Stop => out.push(A::Stop),
        }
    }
    let mut used = HashSet::new();
    gotos(&out, &mut used);
    prune(&mut out, &used);
    out
}

fn gotos(v: &[A], u: &mut HashSet<usize>) {
    for a in v {
        match a {
            A::Goto(x) => {
                u.insert(*x);
            }
            A::If(_, x, y) => {
                gotos(x, u);
                gotos(y, u);
            }
            A::Loop(x) | A::While(_, x) | A::DoWhile(x, _) => gotos(x, u),
            A::Switch(_, c) => c.iter().for_each(|c| gotos(&c.1, u)),
            _ => {}
        }
    }
}

impl G<'_> {
    fn tree(&mut self, x: usize, cx: Cx, out: &mut Vec<A>) {
        if self.header.contains(&x) {
            let aft = self.after.get(&x).cloned().unwrap_or_default();
            let lf = aft.first().copied().or(cx.follow);
            let mut b = Vec::new();
            self.within(x, Cx { follow: Some(x), lh: Some(x), lf, in_switch: false }, &mut b);
            out.push(A::Loop(b));
            self.seq(&aft, cx, out);
        } else {
            self.within(x, cx, out);
        }
    }

    fn seq(&mut self, v: &[usize], cx: Cx, out: &mut Vec<A>) {
        for (i, &b) in v.iter().enumerate() {
            out.push(A::Label(b));
            let follow = v.get(i + 1).copied().or(cx.follow);
            self.tree(b, Cx { follow, ..cx }, out);
        }
    }

    fn within(&mut self, x: usize, cx: Cx, out: &mut Vec<A>) {
        let kids = self.inner.get(&x).cloned().unwrap_or_default();
        let follow = kids.first().copied().or(cx.follow);
        self.block(x, Cx { follow, ..cx }, out);
        self.seq(&kids, cx, out);
    }

    fn go(&mut self, from: usize, to: usize, cx: Cx, out: &mut Vec<A>) {
        if Some(to) == cx.follow {
            return;
        }
        let back = self.rpo[to] <= self.rpo[from];
        if back {
            if cx.lh == Some(to) {
                out.push(A::Continue);
            } else {
                self.used.insert(to);
                out.push(A::Goto(to));
            }
        } else if cx.lh.is_some() && cx.lf == Some(to) && !cx.in_switch && !self.in_loop(cx, to) {
            out.push(A::Break);
        } else if self.placed.contains(&to) {
            self.used.insert(to);
            out.push(A::Goto(to));
        } else {
            self.tree(to, cx, out);
        }
    }

    fn in_loop(&self, cx: Cx, b: usize) -> bool {
        cx.lh.is_some_and(|h| self.body[&h].contains(&b))
    }

    fn block(&mut self, x: usize, cx: Cx, out: &mut Vec<A>) {
        let b = &self.f.blocks[x];
        if self.header.contains(&x) && !self.placed.contains(&x) {
            out.push(A::Label(x));
        }
        out.extend(b.s.iter().cloned().map(A::S));
        match b.t.clone() {
            T::Jump(t) => self.go(x, t, cx, out),
            T::If(c, t, e) => {
                let (mut a, mut z) = (Vec::new(), Vec::new());
                self.go(x, t, cx, &mut a);
                self.go(x, e, cx, &mut z);
                if a.is_empty() {
                    if !z.is_empty() {
                        out.push(A::If(negate(c), z, vec![]));
                    }
                } else {
                    out.push(A::If(c, a, z));
                }
            }
            T::Switch(e, v) => {
                let mut cases: Vec<(Vec<u32>, usize)> = Vec::new();
                for (i, t) in v.iter().enumerate() {
                    match cases.iter_mut().find(|c| c.1 == *t) {
                        Some(c) => c.0.push(i as u32),
                        None => cases.push((vec![i as u32], *t)),
                    }
                }
                let c = cases
                    .into_iter()
                    .map(|(k, t)| {
                        let mut a = Vec::new();
                        self.go(x, t, Cx { in_switch: true, ..cx }, &mut a);
                        (k, a)
                    })
                    .collect();
                out.push(A::Switch(e, c));
            }
            T::Ret(v) => out.push(A::Ret(v)),
            T::Stop => out.push(A::Stop),
        }
        let _ = &self.idom;
    }
}

fn prune(v: &mut Vec<A>, used: &HashSet<usize>) {
    v.retain(|a| !matches!(a, A::Label(x) if !used.contains(x)));
    for a in v.iter_mut() {
        match a {
            A::If(_, x, y) => {
                prune(x, used);
                prune(y, used);
            }
            A::Loop(x) | A::While(_, x) | A::DoWhile(x, _) => prune(x, used),
            A::Switch(_, c) => c.iter_mut().for_each(|c| prune(&mut c.1, used)),
            _ => {}
        }
    }
}

fn ends(v: &[A]) -> bool {
    matches!(v.last(), Some(A::Ret(_) | A::Goto(_) | A::Break | A::Continue | A::Stop))
        || matches!(v.last(), Some(A::If(_, x, y)) if ends(x) && ends(y))
}

fn has_continue(v: &[A]) -> bool {
    v.iter().any(|a| match a {
        A::Continue => true,
        A::If(_, x, y) => has_continue(x) || has_continue(y),
        A::Switch(_, c) => c.iter().any(|c| has_continue(&c.1)),
        _ => false,
    })
}

fn polish(v: &mut Vec<A>) {
    for a in v.iter_mut() {
        match a {
            A::If(_, x, y) => {
                polish(x);
                polish(y);
            }
            A::Loop(x) => polish(x),
            A::Switch(_, c) => c.iter_mut().for_each(|c| polish(&mut c.1)),
            _ => {}
        }
        if let A::Loop(x) = a {
            // A trailing `continue` is implied.
            if x.last() == Some(&A::Continue) {
                x.pop();
            }
            match &x[..] {
                [A::If(c, t, e), ..] if t[..] == [A::Break] && e.is_empty() => {
                    let c = negate(c.clone());
                    let r = x[1..].to_vec();
                    *a = A::While(c, r);
                    continue;
                }
                [A::If(c, t, e)] if e[..] == [A::Break] && !t.is_empty() => {
                    *a = A::While(c.clone(), t.clone());
                    continue;
                }
                [A::If(c, t, e), ..] if e[..] == [A::Break] && !ends(t) => {
                    let (c, mut r) = (c.clone(), t.clone());
                    r.extend(x[1..].iter().cloned());
                    *a = A::While(c, r);
                    continue;
                }
                _ => {}
            }
            if let Some(A::If(c, t, e)) = x.last() {
                if e.is_empty() && t[..] == [A::Break] && !has_continue(&x[..x.len() - 1]) {
                    let c = negate(c.clone());
                    let r = x[..x.len() - 1].to_vec();
                    *a = A::DoWhile(r, c);
                } else if t[..] == [A::Continue] && e[..] == [A::Break] && !has_continue(&x[..x.len() - 1]) {
                    let c = c.clone();
                    let r = x[..x.len() - 1].to_vec();
                    *a = A::DoWhile(r, c);
                }
            }
        }
    }
    // `if (c) { ...return } else { X }` reads better flat.
    let mut out = Vec::with_capacity(v.len());
    for a in v.drain(..) {
        match a {
            A::If(c, x, y) if !y.is_empty() && ends(&x) && !ends(&y) => {
                out.push(A::If(c, x, vec![]));
                out.extend(y);
            }
            A::If(c, x, y) if !y.is_empty() && ends(&y) && !ends(&x) => {
                out.push(A::If(negate(c), y, vec![]));
                out.extend(x);
            }
            a => out.push(a),
        }
    }
    // Nothing runs after an unconditional exit, up to the next label.
    let mut dead = false;
    out.retain(|a| {
        if matches!(a, A::Label(_)) {
            dead = false;
        }
        let keep = !dead;
        if matches!(a, A::Ret(_) | A::Goto(_) | A::Break | A::Continue | A::Stop) {
            dead = true;
        }
        keep
    });
    *v = out;
}
