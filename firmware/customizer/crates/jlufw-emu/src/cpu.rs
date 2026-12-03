//! pi32v2 interpreter.

use std::collections::HashMap;

use crate::dis::Dis;
use crate::ir::*;

/// Return address that ends a [`Cpu::call`].
const RETURN: u32 = 0xFFFF_FFF0;
pub const RAM_BASE: u32 = 0x0010_0000;
/// The chip has less; the excess is the emulator heap.
const RAM_SIZE: usize = 0x0040_0000;
pub const FLASH_BASE: u32 = 0x0600_0000;
pub const APP: u32 = FLASH_BASE;
/// PSRAM: the firmware's `lcdMallocPsramBuff` heap spans 0x2000000..0x21FFFF0 [L] (`sub_6126640`).
pub const PSRAM_BASE: u32 = 0x0200_0000;
pub const PSRAM_SIZE: usize = 0x0020_0000;
/// External flash as the CPU reads it: `sfc1_flash_addr2cpu_addr(a) = a + 0x4000000` [L].
pub const EXT_CPU: u32 = 0x0400_0000;
pub const EXT_CPU_SIZE: usize = 0x0100_0000;

#[derive(Debug, Clone)]
pub struct Fault {
    pub pc: u32,
    pub msg: String,
    pub trace: Vec<u32>,
}

impl std::fmt::Display for Fault {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{} en {:#x}", self.msg, self.pc)
    }
}

/// Native replacement for a firmware/ROM function. Gets the CPU with the arguments in r0..r3 and
/// on the stack; whatever it leaves in r0 (r1) is the result.
pub type Hook<T> = fn(&mut Cpu<T>) -> Result<(), String>;

pub struct Cpu<T> {
    pub r: [u32; 20],
    pub pc: u32,
    carry: bool,
    zero: bool,
    neg: bool,
    over: bool,
    /// (else start, end) of the conditional block whose true side is running
    skip: Vec<(u32, u32)>,
    /// (start, end, count register, iterations left). The hardware takes the count when the loop
    /// starts: newlib's memmove uses the count register as data inside the body (`rep 4 r6 { r6 =
    /// b[r1++=1] (u); b[r3++=1] = r6 }`), which only copies right if the register does not steer
    /// the loop. The register is still counted down alongside, as before, for code that reads it.
    rep: Option<(u32, u32, Option<u8>, u32)>,
    pub ram: Vec<u8>,
    pub psram: Vec<u8>,
    pub flash: Vec<u8>,
    /// The external flash behind the CPU window at [`EXT_CPU`], kept by the host (read only here).
    pub ext_window: Option<fn(&T) -> &[u8]>,
    /// Fault on running from the external window outside the PC ranges core 0 has programmed
    /// (0xFFE218..0xFFE22C, pairs of high, low), as the chip does (docs/05 §4). Off by default: the
    /// emulator does not run `debug_init`.
    pub pc_limits: bool,
    pub dis: Dis,
    pub hooks: HashMap<u32, Hook<T>>,
    /// Run when execution reaches the address, before the instruction; the code still runs.
    pub observers: HashMap<u32, Hook<T>>,
    /// Host state available to hooks.
    pub host: T,
    pub steps: u64,
    pub budget: u64,
    /// Peripheral registers touched, for diagnostics.
    pub io: HashMap<u32, u32>,
    recent: [u32; 32],
    /// Return addresses of the calls in flight (diagnostics).
    pub calls: Vec<(u32, u32)>,
    pub probe: Option<Probe>,
    /// When set, instructions executed per 4 KB page of code (`pc >> 12`): a cheap profiler.
    pub profile: Option<HashMap<u32, u64>>,
    /// Set by a hook that would block: the running task stops there and can be resumed.
    pub blocked: bool,
    /// The lowest SP seen since it was last reset (stack depth of a call: set it to u32::MAX first).
    pub sp_min: u32,
}

/// What a call does in a probed run (see [`Probe`]).
#[derive(Clone, Default, Debug)]
pub struct Site {
    pub args: Vec<u8>,
    pub nstk: u32,
    pub clobber: u32,
    pub tail: bool,
    /// Never comes back.
    pub stop: bool,
}

/// Runs one function alone: memory is made up from a seed, calls are recorded instead of entered
/// and answer with made-up values. The decompiler's C runs under the same rules.
pub struct Probe {
    pub seed: u32,
    pub mem: HashMap<u32, u8>,
    pub sites: std::rc::Rc<HashMap<u32, Site>>,
    /// Ranges that keep their real contents.
    pub real: std::rc::Rc<Vec<(u32, Vec<u8>)>>,
    pub dict: std::rc::Rc<Vec<u32>>,
    pub log: Vec<u32>,
    pub calls: u32,
    /// Ended in a call that never comes back.
    pub stopped: bool,
    /// Addresses executed.
    pub seen: std::collections::HashSet<u32>,
}

pub fn mix(a: u32, b: u32) -> u32 {
    let mut h = a ^ b.wrapping_mul(0x9E37_79B1);
    h ^= h >> 15;
    h = h.wrapping_mul(0x85EB_CA77);
    h ^= h >> 13;
    h = h.wrapping_mul(0xC2B2_AE3D);
    h ^ h >> 16
}

/// A plausible 32-bit value.
/// `dict` holds the constants the function compares with, to reach both sides of its tests.
pub fn made_up(seed: u32, key: u32, dict: &[u32]) -> u32 {
    let h = mix(seed, key);
    if seed & 4 != 0 && h & 0x30 != 0 && !dict.is_empty() {
        return dict[(h >> 8) as usize % dict.len()].wrapping_add((h & 1) & (h >> 1));
    }
    match seed & 3 {
        0 => {
            if h % 3 == 0 {
                0
            } else {
                h >> 8 & 7
            }
        }
        1 => h >> 8 & 63,
        2 => h,
        _ => match h >> 30 {
            0 => 0,
            1 => h & 0xFF,
            2 => 0x0010_0000 + (h & 0x3_FFFC),
            _ => h.wrapping_mul(0x2545_F491),
        },
    }
}

impl Probe {
    fn byte(&self, a: u32) -> u8 {
        if let Some(b) = self.mem.get(&a) {
            return *b;
        }
        for (base, d) in self.real.iter() {
            if a >= *base && ((a - base) as usize) < d.len() {
                return d[(a - base) as usize];
            }
        }
        (made_up(self.seed, a & !3, &self.dict) >> (8 * (a & 3))) as u8
    }
    fn load(&self, a: u32, n: usize) -> u32 {
        (0..n as u32).fold(0, |v, i| v | (self.byte(a.wrapping_add(i)) as u32) << (8 * i))
    }
}

/// A suspended task.
#[derive(Clone)]
pub struct Context {
    r: [u32; 20],
    pc: u32,
    skip: Vec<(u32, u32)>,
    rep: Option<(u32, u32, Option<u8>, u32)>,
    calls: Vec<(u32, u32)>,
}

impl Context {
    /// A task about to enter `f` with its own stack.
    pub fn new(f: u32, stack: u32) -> Context {
        let mut r = [0; 20];
        r[SP as usize] = stack;
        r[RETS as usize] = RETURN;
        Context { r, pc: f, skip: Vec::new(), rep: None, calls: vec![(f, RETURN)] }
    }
}

impl<T> Cpu<T> {
    pub fn new(dis: Dis, flash: Vec<u8>, host: T) -> Cpu<T> {
        Cpu {
            r: [0; 20],
            pc: 0,
            carry: false,
            zero: false,
            neg: false,
            over: false,
            skip: Vec::new(),
            rep: None,
            ram: vec![0; RAM_SIZE],
            psram: vec![0; PSRAM_SIZE],
            flash,
            ext_window: None,
            pc_limits: false,
            dis,
            hooks: HashMap::new(),
            observers: HashMap::new(),
            host,
            steps: 0,
            budget: 50_000_000,
            io: HashMap::new(),
            recent: [0; 32],
            sp_min: u32::MAX,
            calls: Vec::new(),
            probe: None,
            profile: None,
            blocked: false,
        }
    }

    // ---------------------------------------------------------------- memory

    fn slice(&self, a: u32, n: usize) -> Option<&[u8]> {
        if a >= RAM_BASE && ((a - RAM_BASE) as usize) + n <= RAM_SIZE {
            let o = (a - RAM_BASE) as usize;
            return Some(&self.ram[o..o + n]);
        }
        if a >= PSRAM_BASE && ((a - PSRAM_BASE) as usize) + n <= PSRAM_SIZE {
            let o = (a - PSRAM_BASE) as usize;
            return Some(&self.psram[o..o + n]);
        }
        if a >= EXT_CPU && ((a - EXT_CPU) as usize) + n <= EXT_CPU_SIZE {
            let o = (a - EXT_CPU) as usize;
            return self.ext_window.and_then(|f| f(&self.host).get(o..o + n));
        }
        let o = a.checked_sub(FLASH_BASE)? as usize;
        self.flash.get(o..o + n)
    }

    pub fn load(&self, a: u32, n: usize) -> Result<u32, String> {
        if let Some(p) = &self.probe {
            return Ok(p.load(a, n));
        }
        match self.slice(a, n) {
            Some(b) => Ok(b.iter().rev().fold(0, |v, &x| v << 8 | x as u32)),
            // Peripheral window: reads as last written, else zero.
            None if a >= 0x00F0_0000 && a < 0x0110_0000 || a < 0x8000_0000 && a >= 0x1000_0000 => {
                Ok(self.io.get(&a).copied().unwrap_or(0))
            }
            // Boot ROM / null page: not in our files. Real code does read through null now and then.
            None if a < 0x4_0000 => Ok(0),
            None => Err(format!("lectura de {n} B en {a:#x}, fuera de la memoria conocida")),
        }
    }
    pub fn store(&mut self, a: u32, n: usize, v: u32) -> Result<(), String> {
        if let Some(p) = &mut self.probe {
            for (i, b) in v.to_le_bytes()[..n].iter().enumerate() {
                p.mem.insert(a.wrapping_add(i as u32), *b);
            }
            return Ok(());
        }
        if a >= RAM_BASE && ((a - RAM_BASE) as usize) + n <= RAM_SIZE {
            let o = (a - RAM_BASE) as usize;
            self.ram[o..o + n].copy_from_slice(&v.to_le_bytes()[..n]);
            return Ok(());
        }
        if a >= PSRAM_BASE && ((a - PSRAM_BASE) as usize) + n <= PSRAM_SIZE {
            let o = (a - PSRAM_BASE) as usize;
            self.psram[o..o + n].copy_from_slice(&v.to_le_bytes()[..n]);
            return Ok(());
        }
        if a >= 0x00F0_0000 && a < 0x0110_0000 {
            self.io.insert(a, v);
            return Ok(());
        }
        Err(format!("escritura de {n} B en {a:#x}, fuera de la RAM"))
    }
    pub fn w(&self, a: u32) -> Result<u32, String> {
        self.load(a, 4)
    }
    pub fn h(&self, a: u32) -> Result<u32, String> {
        self.load(a, 2)
    }
    pub fn b(&self, a: u32) -> Result<u32, String> {
        self.load(a, 1)
    }
    pub fn bytes(&self, a: u32, n: usize) -> Result<Vec<u8>, String> {
        if a < 0x4_0000 {
            return Ok(vec![0; n]); // see `load`
        }
        self.slice(a, n).map(<[u8]>::to_vec).ok_or_else(|| format!("bloque de {n} B en {a:#x} fuera de memoria"))
    }
    pub fn write(&mut self, a: u32, d: &[u8]) -> Result<(), String> {
        if a >= PSRAM_BASE && ((a - PSRAM_BASE) as usize) + d.len() <= PSRAM_SIZE {
            let o = (a - PSRAM_BASE) as usize;
            self.psram[o..o + d.len()].copy_from_slice(d);
            return Ok(());
        }
        if a < RAM_BASE || (a - RAM_BASE) as usize + d.len() > RAM_SIZE {
            return Err(format!("escritura de {} B en {a:#x}, fuera de la RAM", d.len()));
        }
        let o = (a - RAM_BASE) as usize;
        self.ram[o..o + d.len()].copy_from_slice(d);
        Ok(())
    }
    pub fn cstr(&self, a: u32) -> Result<Vec<u8>, String> {
        let mut v = Vec::new();
        loop {
            match self.b(a + v.len() as u32)? {
                0 => return Ok(v),
                c => v.push(c as u8),
            }
        }
    }
    /// Stack argument `n` (0-based) as seen by a hook or on function entry.
    pub fn arg(&self, n: u32) -> Result<u32, String> {
        self.w(self.r[SP as usize] + n * 4)
    }

    // ------------------------------------------------------------- execution

    fn swap(&mut self, c: &mut Context) {
        std::mem::swap(&mut self.r, &mut c.r);
        std::mem::swap(&mut self.pc, &mut c.pc);
        std::mem::swap(&mut self.skip, &mut c.skip);
        std::mem::swap(&mut self.rep, &mut c.rep);
        std::mem::swap(&mut self.calls, &mut c.calls);
    }

    /// Run a task until it blocks again (`true`) or returns (`false`).
    pub fn resume(&mut self, c: &mut Context) -> Result<bool, Fault> {
        self.swap(c);
        let limit = self.steps + self.budget;
        self.blocked = false;
        let mut res = self.hook_or_stay().map_err(|m| self.fault(m));
        while res.is_ok() && !self.blocked && self.pc != RETURN {
            res = if self.steps > limit {
                Err(self.fault("demasiadas instrucciones (¿bucle de espera?)".into()))
            } else {
                self.step().map_err(|m| self.fault(m))
            };
        }
        let blocked = std::mem::take(&mut self.blocked);
        self.swap(c);
        res.map(|_| blocked)
    }

    /// Call a function with register arguments and run it to completion.
    pub fn call(&mut self, f: u32, args: &[u32]) -> Result<u32, Fault> {
        let saved = (self.r, self.pc, std::mem::take(&mut self.skip), self.rep.take(), self.calls.len());
        for (i, a) in args.iter().take(4).enumerate() {
            self.r[i] = *a;
        }
        for (i, a) in args.iter().skip(4).enumerate() {
            let sp = self.r[SP as usize] - 4 * (args.len() as u32 - 4);
            self.store(sp + i as u32 * 4, 4, *a).map_err(|m| self.fault(m))?;
        }
        self.r[SP as usize] -= 4 * args.len().saturating_sub(4) as u32;
        self.r[RETS as usize] = RETURN;
        self.pc = f;
        let limit = self.steps + self.budget;
        let mut res = Ok(());
        if let Err(m) = self.hook_or_stay() {
            res = Err(self.fault(m));
        }
        while res.is_ok() && self.pc != RETURN {
            if self.steps > limit {
                res = Err(self.fault("demasiadas instrucciones (¿bucle de espera?)".into()));
                break;
            }
            if let Err(m) = self.step() {
                res = Err(self.fault(m));
            } else if self.blocked {
                self.blocked = false;
                res = Err(self.fault("una función auxiliar intentó bloquearse".into()));
            }
        }
        let out = self.r[0];
        self.r = saved.0;
        self.pc = saved.1;
        self.skip = saved.2;
        self.rep = saved.3;
        self.calls.truncate(saved.4);
        res.map(|_| out)
    }

    pub fn fault(&self, msg: String) -> Fault {
        Fault { pc: self.pc, msg, trace: self.calls.iter().rev().take(12).map(|c| c.0).collect() }
    }

    /// Run the hook at `pc`, if any, as if it were a function that returns.
    fn hook_or_stay(&mut self) -> Result<(), String> {
        while let Some(h) = self.hooks.get(&self.pc).copied() {
            let ret = self.r[RETS as usize];
            h(self)?;
            if self.blocked {
                // Stay on the hook: it runs again when the task is resumed.
                return Ok(());
            }
            self.calls.pop();
            self.pc = ret;
            if ret == RETURN {
                break;
            }
        }
        Ok(())
    }

    fn enter(&mut self, target: u32, ret: u32) -> Result<(), String> {
        self.calls.push((target, ret));
        self.r[RETS as usize] = ret;
        self.pc = target;
        self.hook_or_stay()
    }

    /// Record a call of a probed run. False when there is no probe.
    fn probe_call(&mut self, at: u32, target: u32) -> bool {
        let Some(mut p) = self.probe.take() else { return false };
        let site = p.sites.get(&at).cloned().unwrap_or_default();
        p.log.push(target);
        for r in &site.args {
            p.log.push(self.r[*r as usize]);
        }
        for i in 0..site.nstk {
            p.log.push(p.load(self.r[SP as usize].wrapping_add(4 * i), 4));
        }
        p.calls += 1;
        for r in 0..16u32 {
            if site.clobber >> r & 1 != 0 {
                self.r[r as usize] = made_up(p.seed, 0x8000_0000 | p.calls * 16 + r, &p.dict);
            }
        }
        if site.stop {
            p.stopped = true;
            self.pc = RETURN;
        }
        self.probe = Some(p);
        true
    }
    /// A jump that leaves the function, in a probed run.
    fn probe_tail(&mut self, at: u32, target: u32) -> bool {
        let tail = self.probe.as_ref().is_some_and(|p| p.sites.get(&at).is_some_and(|s| s.tail));
        if tail {
            self.probe_call(at, target);
            if self.pc != RETURN {
                self.pc = self.r[RETS as usize];
            }
        }
        tail
    }

    /// Run `f` under `probe` with these registers; gives it back with the final registers.
    pub fn run_probe(&mut self, f: u32, regs: [u32; 16], sp: u32, steps: u64, probe: Probe) -> (Probe, [u32; 20], Result<(), String>) {
        let saved = (self.r, self.pc, std::mem::take(&mut self.skip), self.rep.take());
        let hooks = std::mem::take(&mut self.hooks);
        self.probe = Some(probe);
        self.r[..16].copy_from_slice(&regs);
        self.r[SP as usize] = sp;
        self.r[RETS as usize] = RETURN;
        self.pc = f;
        self.calls.clear();
        let limit = self.steps + steps;
        let mut res = Ok(());
        while res.is_ok() && self.pc != RETURN {
            res = if self.steps > limit { Err("límite".into()) } else { self.step() };
        }
        let out = self.r;
        self.r = saved.0;
        self.pc = saved.1;
        self.skip = saved.2;
        self.rep = saved.3;
        self.hooks = hooks;
        (self.probe.take().unwrap(), out, res)
    }

    fn step(&mut self) -> Result<(), String> {
        let at = self.pc;
        self.recent[(self.steps & 31) as usize] = at;
        self.sp_min = self.sp_min.min(self.r[SP as usize]);
        if let Some(p) = &mut self.probe {
            p.seen.insert(at);
        }
        if self.pc_limits && at >= EXT_CPU && ((at - EXT_CPU) as usize) < EXT_CPU_SIZE {
            let reg = |r: u32| self.io.get(&r).copied().unwrap_or(0);
            let bits = |r: u32| reg(r) & 0x07FF_FFFF;
            if ![0x00FF_E218, 0x00FF_E220, 0x00FF_E228].iter().any(|&r| at >= bits(r + 4) && at < bits(r)) {
                return Err("fuera de los límites de PC de la CPU".into());
            }
        }
        self.steps += 1;
        if let Some(p) = &mut self.profile {
            *p.entry(at >> 12).or_default() += 1;
        }
        if !self.observers.is_empty() {
            if let Some(h) = self.observers.get(&at).copied() {
                h(self)?;
            }
        }
        let insn = self.dis.insn(at)?;
        let next = at + insn.size;
        if insn.parallel {
            // Both halves read the state before the bundle.
            let second = self.dis.insn(next)?;
            let after = next + second.size;
            if let Op::Assign(d @ (Dst::Reg(_) | Dst::Pair(_) | Dst::Low(_) | Dst::High(_)), e, c) = &insn.op {
                let v = self.eval(e, *c)?;
                self.pc = after;
                self.exec(&second.op, next, after)?;
                self.assign(d, v)?;
            } else if let Op::Modify(Dst::Reg(r), b, e) = &insn.op {
                let (x, y) = (self.r[*r as usize] as u64, self.eval(e, false)?);
                let v = match b {
                    Bin::Add => self.add_flags(x as u32, y as u32, false) as u64,
                    Bin::Sub => self.add_flags(x as u32, !(y as u32), true) as u64,
                    _ => self.bin(*b, x, y)?,
                };
                self.pc = after;
                self.exec(&second.op, next, after)?;
                self.r[*r as usize] = v as u32;
            } else if let Op::Insert(r, a, p, l) = &insn.op {
                let v = self.insert(*r, a, p, l)?;
                self.pc = after;
                self.exec(&second.op, next, after)?;
                self.r[*r as usize] = v;
            } else if matches!(insn.op, Op::Modify(Dst::Pair(_), ..)) {
                let before = self.r;
                self.exec(&insn.op, at, next)?;
                let first = std::mem::replace(&mut self.r, before);
                self.pc = after;
                self.exec(&second.op, next, after)?;
                for i in 0..first.len() {
                    if first[i] != before[i] {
                        self.r[i] = first[i];
                    }
                }
            } else {
                return Err(format!("par no previsto: '{}' ‖ '{}'", self.dis.text(at), self.dis.text(next)));
            }
            return self.fallthrough(after);
        }
        self.pc = next;
        self.exec(&insn.op, at, next)?;
        self.fallthrough(next)
    }

    /// Loop ends and else-skips, when execution simply moved on to `next`.
    fn fallthrough(&mut self, next: u32) -> Result<(), String> {
        if self.pc != next {
            return Ok(());
        }
        let mut next = next;
        if let Some(i) = self.skip.iter().rposition(|s| s.0 == next) {
            self.pc = self.skip[i].1;
            self.skip.truncate(i);
            // A conditional block can be the last thing in a loop body.
            next = self.pc;
        }
        self.loop_end(next)
    }

    /// Control reached `next`: go round again if that is the end of the running loop.
    fn loop_end(&mut self, next: u32) -> Result<(), String> {
        if let Some((start, end, reg, left)) = &mut self.rep {
            if next == *end {
                if let Some(r) = *reg {
                    self.r[r as usize] = self.r[r as usize].wrapping_sub(1);
                }
                *left -= 1;
                if *left != 0 {
                    self.pc = *start;
                } else {
                    self.rep = None;
                }
            }
        }
        Ok(())
    }

    fn addr(&mut self, m: &Mem) -> u32 {
        let b = m.base as usize;
        let base = self.r[b];
        match m.index {
            Index::Imm(i) => base.wrapping_add(i as u32),
            Index::Reg(r, s) => base.wrapping_add(self.r[r as usize] << s),
            Index::PostImm(i) => {
                self.r[b] = base.wrapping_add(i as u32);
                base
            }
            Index::PostReg(r) => {
                self.r[b] = base.wrapping_add(self.r[r as usize]);
                base
            }
            Index::PreImm(i) => {
                self.r[b] = base.wrapping_add(i as u32);
                self.r[b]
            }
            Index::PreReg(r) => {
                self.r[b] = base.wrapping_add(self.r[r as usize]);
                self.r[b]
            }
        }
    }

    fn read_mem(&mut self, a: u32, w: Width, signed: bool) -> Result<u64, String> {
        Ok(match (w, signed) {
            (Width::B, false) => self.load(a, 1)? as u64,
            (Width::B, true) => self.load(a, 1)? as u8 as i8 as i32 as u32 as u64,
            (Width::H, false) => self.load(a, 2)? as u64,
            (Width::H, true) => self.load(a, 2)? as u16 as i16 as i32 as u32 as u64,
            (Width::W, _) => self.load(a, 4)? as u64,
            (Width::D, _) => self.load(a, 4)? as u64 | (self.load(a + 4, 4)? as u64) << 32,
        })
    }

    fn write_mem(&mut self, a: u32, w: Width, v: u64) -> Result<(), String> {
        match w {
            Width::B => self.store(a, 1, v as u32),
            Width::H => self.store(a, 2, v as u32),
            Width::W => self.store(a, 4, v as u32),
            Width::D => {
                self.store(a, 4, v as u32)?;
                self.store(a + 4, 4, (v >> 32) as u32)
            }
        }
    }

    fn get(&self, r: u8) -> u32 {
        match r {
            PSR => self.over as u32 | (self.carry as u32) << 1 | (self.zero as u32) << 2 | (self.neg as u32) << 3,
            SYS => 0,
            _ => self.r[r as usize],
        }
    }

    fn assign(&mut self, d: &Dst, v: u64) -> Result<(), String> {
        match d {
            Dst::Reg(SYS | PSR) => {}
            Dst::Reg(r) => self.r[*r as usize] = v as u32,
            Dst::Pair(l) => {
                self.r[*l as usize] = v as u32;
                self.r[*l as usize + 1] = (v >> 32) as u32;
            }
            Dst::Low(r) => self.r[*r as usize] = self.r[*r as usize] & 0xFFFF_0000 | v as u32 & 0xFFFF,
            Dst::High(r) => self.r[*r as usize] = self.r[*r as usize] & 0xFFFF | (v as u32) << 16,
            Dst::Mem(m) => {
                let a = self.addr(m);
                self.write_mem(a, m.width, v)?;
            }
        }
        Ok(())
    }

    fn add_flags(&mut self, a: u32, b: u32, c: bool) -> u32 {
        let s = a as u64 + b as u64 + c as u64;
        let r = s as u32;
        self.carry = s >> 32 != 0;
        self.over = (!(a ^ b) & (a ^ r)) >> 31 != 0;
        self.zero = r == 0;
        self.neg = r >> 31 != 0;
        r
    }

    fn eval(&mut self, e: &Expr, flags: bool) -> Result<u64, String> {
        Ok(match e {
            Expr::Reg(r) => self.get(*r) as u64,
            Expr::Pair(l) => self.r[*l as usize] as u64 | (self.r[*l as usize + 1] as u64) << 32,
            Expr::Imm(i) => *i as u64,
            Expr::Mem(m, s) => {
                let a = self.addr(m);
                self.read_mem(a, m.width, *s)?
            }
            Expr::Not(x) => !self.eval(x, false)?,
            Expr::Bin(op, a, b) => {
                let (x, y) = (self.eval(a, false)?, self.eval(b, false)?);
                if flags {
                    let (x, y) = (x as u32, y as u32);
                    return Ok(if *op == Bin::Sub { self.add_flags(x, !y, true) } else { self.add_flags(x, y, false) } as u64);
                }
                // 64-bit shifts and divisions look at the whole pair.
                if matches!(**a, Expr::Pair(_)) {
                    return self.bin64(*op, x, y);
                }
                self.bin(*op, x, y)?
            }
            Expr::AddC(a, b) => {
                let (x, y, c) = (self.eval(a, false)? as u32, self.eval(b, false)? as u32, self.carry);
                self.add_flags(x, y, c) as u64
            }
            Expr::SubC(a, b) => {
                let (x, y, c) = (self.eval(a, false)? as u32, self.eval(b, false)? as u32, self.carry);
                self.add_flags(x, !y, c) as u64
            }
            Expr::Part(r, p, s) => {
                let v = self.r[*r as usize];
                let (v, bits) = match *p {
                    "l" => (v & 0xFFFF, 16),
                    "h" => (v >> 16, 16),
                    "b0" => (v & 0xFF, 8),
                    "b1" => (v >> 8 & 0xFF, 8),
                    "b2" => (v >> 16 & 0xFF, 8),
                    _ => (v >> 24, 8),
                };
                if *s {
                    (((v << (32 - bits)) as i32) >> (32 - bits)) as u32 as u64
                } else {
                    v as u64
                }
            }
            Expr::Extract(a, p, l, s) => {
                let (v, p, l) = (self.eval(a, false)? as u32, self.eval(p, false)? as u32, self.eval(l, false)? as u32);
                if l == 0 {
                    return Ok(0);
                }
                let v = v >> (p & 31);
                let sh = 32 - l.min(32);
                (if *s { ((v << sh) as i32 >> sh) as u32 } else { v << sh >> sh }) as u64
            }
            Expr::Func(name, args, mode) => {
                let mut v = [0u64; 2];
                for (i, a) in args.iter().enumerate().take(2) {
                    v[i] = self.eval(a, false)?;
                }
                let (x, y) = (v[0] as u32, v[1] as u32);
                let f = f32::from_bits(x);
                let round = |f: f32| match *mode {
                    "floor" => f.floor(),
                    "ceil" => f.ceil(),
                    "round" => f.round(),
                    _ => f.trunc(),
                };
                let (xi, yi) = (x as i32, y as i32);
                match *name {
                    "itof" => (xi as f32).to_bits() as u64,
                    "utof" => (x as f32).to_bits() as u64,
                    "ftoi" => round(f) as i32 as u32 as u64,
                    "ftou" => round(f) as u32 as u64,
                    "ftof" => round(f).to_bits() as u64,
                    "abs" => xi.unsigned_abs() as u64,
                    "smin" => xi.min(yi) as u32 as u64,
                    "smax" => xi.max(yi) as u32 as u64,
                    "umin" => x.min(y) as u64,
                    "umax" => x.max(y) as u64,
                    "fmin" => f.min(f32::from_bits(y)).to_bits() as u64,
                    "fmax" => f.max(f32::from_bits(y)).to_bits() as u64,
                    "rev8" => x.swap_bytes() as u64,
                    "rev16" => x.rotate_left(16) as u64,
                    "clz" => x.leading_zeros() as u64,
                    "sat16" if *mode == "u" => x.min(0xFFFF) as u64,
                    "sat16" => xi.clamp(-32768, 32767) as u32 as u64,
                    "sat8" if *mode == "u" => x.min(0xFF) as u64,
                    "sat8" => xi.clamp(-128, 127) as u32 as u64,
                    "smull" => (xi as i64 * yi as i64) as u64,
                    "umull" => x as u64 * y as u64,
                    // Not modelled: in a probed run, any fixed function of its inputs will do.
                    "copex" if self.probe.is_some() => {
                        let k = mix(v[0] as u32, (v[0] >> 32) as u32 ^ y);
                        k as u64 | (mix(k, y) as u64) << 32
                    }
                    n => return Err(format!("función '{n}' no implementada")),
                }
            }
        })
    }

    fn bin(&mut self, op: Bin, x: u64, y: u64) -> Result<u64, String> {
        let (a, b) = (x as u32, y as u32);
        let (f, g) = (f32::from_bits(a), f32::from_bits(b));
        let sh = |v: u32, n: u32, f: fn(u32, u32) -> u32| if n > 31 { f(v, 32) } else { f(v, n) };
        let shl = |v: u32, n: u32| if n > 31 { 0 } else { v << n };
        let shr = |v: u32, n: u32| if n > 31 { 0 } else { v >> n };
        let sar = |v: u32, n: u32| ((v as i32) >> n.min(31)) as u32;
        Ok(match op {
            Bin::Add => a.wrapping_add(b),
            Bin::Sub => a.wrapping_sub(b),
            Bin::Mul => a.wrapping_mul(b),
            Bin::DivU => a.checked_div(b).unwrap_or(0),
            Bin::DivS if b == 0 => 0,
            Bin::DivS => (a as i32).wrapping_div(b as i32) as u32,
            Bin::And => a & b,
            Bin::Or => a | b,
            Bin::Xor => a ^ b,
            Bin::Shl => sh(a, b, shl),
            Bin::Shr => sh(a, b, shr),
            Bin::Sar => sh(a, b, sar),
            Bin::Ror => a.rotate_right(b & 31),
            Bin::Shift if (b as i32) < 0 => shr(a, (b as i32).unsigned_abs()),
            Bin::Shift => shl(a, b),
            Bin::FAdd => canon(f + g),
            Bin::FSub => canon(f - g),
            Bin::FMul => canon(f * g),
            Bin::FDiv => canon(f / g),
            Bin::ModGuard => return Err("operación no prevista".into()),
        } as u64)
    }

    fn bin64(&mut self, op: Bin, x: u64, y: u64) -> Result<u64, String> {
        let n = y as u32;
        Ok(match op {
            Bin::Shl => x.checked_shl(n).unwrap_or(0),
            Bin::Shr => x.checked_shr(n).unwrap_or(0),
            Bin::Sar => ((x as i64) >> n.min(63)) as u64,
            Bin::DivU => x.checked_div(y as u32 as u64).unwrap_or(0),
            Bin::DivS if n == 0 => 0,
            Bin::DivS => (x as i64).wrapping_div(y as u32 as i32 as i64) as u64,
            _ => return Err("operación de 64 bits no prevista".into()),
        })
    }

    fn insert(&mut self, r: u8, a: &Expr, p: &Expr, l: &Expr) -> Result<u32, String> {
        let (v, p, l) = (self.eval(a, false)? as u32, self.eval(p, false)? as u32, self.eval(l, false)? as u32);
        let mask = if l >= 32 { u32::MAX } else { ((1u32 << l) - 1) << p };
        Ok(self.r[r as usize] & !mask | (v << p) & mask)
    }

    fn cond(&mut self, c: &Cond) -> Result<bool, String> {
        if let Some(r) = c.dec {
            self.r[r as usize] = self.r[r as usize].wrapping_sub(1);
        }
        let (a, b) = (self.eval(&c.a, false)? as u32, self.eval(&c.b, false)? as u32);
        use std::cmp::Ordering::*;
        let ord = match c.kind {
            Kind::Unsigned => Some(a.cmp(&b)),
            Kind::Signed => Some((a as i32).cmp(&(b as i32))),
            Kind::Float(_) => f32::from_bits(a).partial_cmp(&f32::from_bits(b)),
        };
        let Some(o) = ord else { return Ok(matches!(c.kind, Kind::Float(true))) };
        Ok(match c.cmp {
            Cmp::Eq => o == Equal,
            Cmp::Ne => o != Equal,
            Cmp::Lt => o == Less,
            Cmp::Le => o != Greater,
            Cmp::Gt => o == Greater,
            Cmp::Ge => o != Less,
        })
    }

    fn jump(&mut self, t: u32) {
        self.pc = t;
    }

    fn exec(&mut self, op: &Op, at: u32, next: u32) -> Result<(), String> {
        match op {
            Op::Nop => {}
            Op::Assign(d, e, flags) => {
                let v = self.eval(e, *flags)?;
                self.assign(d, v)?;
                if *d == Dst::Reg(SP) && self.r[SP as usize] < RAM_BASE {
                    return Err("pila corrupta".into());
                }
            }
            Op::Modify(d, b, e) => match d {
                Dst::Mem(m) => {
                    let y = self.eval(e, false)?;
                    let a = self.addr(m);
                    let x = self.read_mem(a, m.width, false)?;
                    let v = self.bin(*b, x, y)?;
                    self.write_mem(a, m.width, v)?;
                }
                Dst::Pair(l) => {
                    let y = self.eval(e, false)?;
                    let x = self.eval(&Expr::Pair(*l), false)?;
                    let v = self.bin64(*b, x, y)?;
                    self.assign(d, v)?;
                }
                Dst::Reg(r) => {
                    let y = self.eval(e, false)?;
                    let x = self.get(*r) as u64;
                    let v = match b {
                        Bin::Add => self.add_flags(x as u32, y as u32, false) as u64,
                        Bin::Sub => self.add_flags(x as u32, !(y as u32), true) as u64,
                        _ => self.bin(*b, x, y)?,
                    };
                    self.assign(d, v)?;
                }
                _ => return Err(format!("no implementada: '{}'", self.dis.text(at))),
            },
            Op::Mac(l, neg, a, b, signed) => {
                let (x, y) = (self.eval(a, false)? as u32, self.eval(b, false)? as u32);
                let p = if *signed { (x as i32 as i64 * y as i32 as i64) as u64 } else { x as u64 * y as u64 };
                let acc = self.eval(&Expr::Pair(*l), false)?;
                let v = if *neg { acc.wrapping_sub(p) } else { acc.wrapping_add(p) };
                self.assign(&Dst::Pair(*l), v)?;
            }
            Op::Insert(r, a, p, l) => self.r[*r as usize] = self.insert(*r, a, p, l)?,
            Op::Push(list) => {
                let sp = self.r[SP as usize] - 4 * list.len() as u32;
                for (i, r) in list.iter().enumerate() {
                    let v = self.get(*r);
                    self.store(sp + 4 * i as u32, 4, v)?;
                }
                self.r[SP as usize] = sp;
            }
            Op::Pop(list) => {
                let sp = self.r[SP as usize];
                let mut ret = None;
                for (i, r) in list.iter().enumerate() {
                    let v = self.load(sp + 4 * i as u32, 4)?;
                    match *r {
                        POP_PC => ret = Some(v),
                        SYS | PSR => {}
                        r => self.r[r as usize] = v,
                    }
                }
                self.r[SP as usize] = sp + 4 * list.len() as u32;
                if let Some(t) = ret {
                    self.calls.pop();
                    self.pc = t;
                }
            }
            Op::LoadMulti(list, b, wb) => {
                let mut a = self.r[*b as usize];
                for r in list {
                    self.r[*r as usize] = self.load(a, 4)?;
                    a += 4;
                }
                if *wb && !list.contains(b) {
                    self.r[*b as usize] = a;
                }
            }
            Op::StoreMulti(b, list, wb) => {
                let mut a = self.r[*b as usize];
                for r in list {
                    let v = self.get(*r);
                    self.store(a, 4, v)?;
                    a += 4;
                }
                if *wb {
                    self.r[*b as usize] = a;
                }
            }
            Op::Goto(t) => {
                if !self.probe_tail(at, *t) {
                    self.jump(*t);
                    // A tail call (the compiler's `goto` to a function) may land on a hooked function.
                    self.hook_or_stay()?;
                }
                return Ok(());
            }
            Op::GotoReg(r) => {
                let t = self.r[*r as usize];
                if self.probe_tail(at, t) {
                    return Ok(());
                }
                self.jump(t);
                // A tail call may land on a hooked function.
                self.hook_or_stay()?;
            }
            Op::Branch(c, t) => {
                if self.cond(c)? && !self.probe_tail(at, *t) {
                    self.jump(*t);
                }
            }
            Op::BranchEq(t) => {
                if self.zero {
                    self.jump(*t);
                }
            }
            Op::If(c, els, end) => {
                if *end == 0 {
                    return Err(format!("bloque sin cerrar: '{}'", self.dis.text(at)));
                }
                if !self.cond(c)? {
                    self.pc = *els;
                    if els == end {
                        self.loop_end(*els)?;
                    }
                } else if els != end {
                    self.skip.retain(|s| s.0 != *els);
                    self.skip.push((*els, *end));
                }
            }
            Op::Rep(n, start, end) => {
                if *end == 0 {
                    return Err(format!("bucle sin cerrar: '{}'", self.dis.text(at)));
                }
                let left = match n {
                    Ok(r) => self.r[*r as usize],
                    Err(k) => *k,
                };
                if left == 0 {
                    self.pc = *end;
                } else {
                    self.rep = Some((*start, *end, n.ok(), left));
                }
            }
            Op::Call(t) if self.probe_call(at, *t) => {}
            Op::Call(t) => self.enter(*t, next)?,
            Op::CallReg(r) => {
                let t = self.r[*r as usize];
                if self.probe_call(at, t) {
                    return Ok(());
                }
                if t == 0 {
                    return Err("llamada a puntero nulo".into());
                }
                self.enter(t, next)?;
            }
            Op::Ret => {
                self.calls.pop();
                self.pc = self.r[RETS as usize];
            }
            Op::TableB(r) => {
                let o = self.load(next + self.r[*r as usize], 1)?;
                self.jump(next + 2 * o);
            }
            Op::TableH(r) => {
                let o = self.load(next + self.r[*r as usize], 2)?;
                self.jump(next + 2 * o);
            }
            Op::TestSet => self.zero = false,
            Op::Unsupported => return Err(format!("instrucción no implementada: '{}'", self.dis.text(at))),
        }
        Ok(())
    }
}

/// One NaN pattern for every host.
pub fn canon(f: f32) -> u32 {
    if f.is_nan() {
        0x7FC0_0000
    } else {
        f.to_bits()
    }
}
