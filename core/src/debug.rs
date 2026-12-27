//! The debugger: breakpoints of every sort, stepping, tracing and profiling.
//! None of it changes what the machine does, only when it stops.

use crate::bus::{Bus, INTERRUPTS};
use crate::console::{Console, HZ, Moment, Stop, Who};
use crate::expr::{self, Scope};
use crate::names;
use crate::sh2::disasm;
use crate::symbols::Symbols;
use std::collections::{HashMap, HashSet, VecDeque};
use std::hash::{BuildHasherDefault, Hasher};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Execute,
    Read,
    Write,
    Access,
    /// A processor takes an interrupt: by its vector, or any (0).
    Interrupt,
    /// An exception that isn't an interrupt: by its vector, or 0 for any that means something's gone wrong.
    Crash,
    /// The picture gets to a line.
    Scanline,
}
pub const KINDS: [(&str, Kind); 7] =
    [("execute", Kind::Execute), ("read", Kind::Read), ("write", Kind::Write), ("access", Kind::Access), ("interrupt", Kind::Interrupt), ("crash", Kind::Crash), ("scanline", Kind::Scanline)];
/// The interrupts' names for saying which, and their vectors.
pub const SOURCES: [(&str, u32); 16] = [
    ("any", 0), ("vblank-in", 0x40), ("vblank-out", 0x41), ("hblank-in", 0x42), ("timer0", 0x43), ("timer1", 0x44), ("dsp", 0x45), ("sound", 0x46), ("smpc", 0x47), ("pad", 0x48), ("dma2", 0x49), ("dma1", 0x4A), ("dma0", 0x4B), ("dma-illegal", 0x4C), ("drawn", 0x4D), ("cd", 0x50),
];
/// What a processor calls an exception or an interrupt.
pub fn vector(v: u8, slave: bool) -> String {
    match v {
        4 => "Illegal instruction".into(),
        6 => "Illegal instruction in a delay slot".into(),
        9 => "Address error".into(),
        10 => "DMA address error".into(),
        11 => "NMI".into(),
        32..=63 => format!("TRAPA #{v}"),
        0x41 if slave => "HBlank-IN (second processor’s)".into(),
        0x43 if slave => "VBlank-IN (second processor’s)".into(),
        _ => INTERRUPTS.iter().find(|i| i.1 == v && i.0 != "?").map_or(format!("Vector 0x{v:X}"), |i| i.0.into()),
    }
}
/// Which processor something's for.
pub const CPUS: [&str; 2] = ["master", "slave"];

#[derive(Clone, Debug)]
pub struct Breakpoint {
    pub id: u32,
    pub kind: Kind,
    pub address: u32,
    pub length: u32,
    /// Only when this is true (if it isn't empty).
    pub condition: String,
    /// Write this to the log, and carry on.
    pub log: String,
    /// Let it pass this many times first.
    pub ignore: u32,
    pub hits: u32,
    pub enabled: bool,
    /// Only for one of the processors: the first, or the second.
    pub cpu: Option<bool>,
}

/// What a step is waiting for.
#[derive(Clone, PartialEq, Debug)]
pub enum Goal {
    Instructions(u64),
    /// An address, with the stack at least this high (so not in a deeper call).
    At { pc: u32, sp: u32 },
    Frame(u64),
    /// A line of the picture, after a time.
    Scanline(usize, u64),
    Interrupt(u64),
    /// Another source line: `over` stays out of calls; `away` is where a call being stepped over returns to.
    Line { file: String, line: u32, over: bool, away: Option<(u32, u32)> },
}

#[derive(Clone, Debug, Default)]
pub struct Reason {
    /// "breakpoint" or "step".
    pub kind: String,
    pub text: String,
    pub breakpoint: Option<u32>,
}

#[derive(Clone, Copy)]
pub struct Traced {
    pub slave: bool,
    pub pc: u32,
    pub op: u16,
    pub at: u64,
    /// The registers after it.
    pub r: [u32; 16],
    pub pr: u32,
    pub sr: u32,
}

pub struct LogLine {
    pub number: u64,
    pub at: u64,
    pub text: String,
}

#[derive(Default)]
pub struct Quick(u64);
impl Hasher for Quick {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, b: &[u8]) {
        for b in b {
            self.write_u32(*b as u32);
        }
    }
    fn write_u32(&mut self, v: u32) {
        self.0 = (self.0 ^ v as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15).rotate_left(23);
    }
}
type Set = HashSet<u32, BuildHasherDefault<Quick>>;
/// Clocks spent on, and times through, each address.
pub type Profile = HashMap<u32, (u64, u32), BuildHasherDefault<Quick>>;

pub struct Debugger {
    pub breakpoints: Vec<Breakpoint>,
    next_id: u32,
    /// Addresses with an execution breakpoint; and ranges of them.
    marked: Set,
    ranges: Vec<(u32, u32)>,
    any_execute: bool,
    any_interrupt: bool,
    any_crash: bool,
    any_line: bool,
    any_watch: bool,
    pub goal: Option<Goal>,
    pub reason: Option<Reason>,
    /// Which processor's being followed: the second, or the first.
    pub slave: bool,
    /// Don't stop at the instruction execution's resuming from.
    pub pass: Option<Moment>,
    pub trace_on: bool,
    pub trace: VecDeque<Traced>,
    pub trace_size: usize,
    pub profile_on: bool,
    pub profile: Profile,
    pub log: VecDeque<LogLine>,
    pub log_total: u64,
    line_was: usize,
}

impl Default for Debugger {
    fn default() -> Self {
        Debugger {
            breakpoints: vec![], next_id: 1, marked: Set::default(), ranges: vec![], any_execute: false, any_interrupt: false, any_crash: false, any_line: false, any_watch: false, goal: None, reason: None, slave: false, pass: None,
            trace_on: false, trace: VecDeque::new(), trace_size: 1 << 16, profile_on: false, profile: Profile::default(), log: VecDeque::new(), log_total: 0, line_was: 0,
        }
    }
}

/// Registers, symbols and memory, for expressions.
pub struct View<'a> {
    pub c: &'a Console,
    /// Whose registers they are.
    pub slave: bool,
    pub symbols: &'a Symbols,
}
impl Scope for View<'_> {
    fn name(&self, n: &str) -> Option<i64> {
        // (A program's own Frame or Line comes before the machine's.)
        let ours = matches!(n.to_lowercase().as_str(), "frame" | "scanline" | "vblank" | "cycles" | "t" | "s" | "q" | "m");
        let theirs = || self.symbols.address(n).map(i64::from);
        if ours { theirs() } else { None }.or_else(|| register(self.c, self.slave, n).map(i64::from)).or_else(theirs)
    }
    fn read(&self, a: u32, bytes: u32) -> u32 {
        read(self.c, a, bytes)
    }
}
pub fn read(c: &Console, a: u32, bytes: u32) -> u32 {
    (0..bytes).fold(0, |v, i| v << 8 | peek(c, a.wrapping_add(i)).unwrap_or(0) as u32)
}
/// What's at an address: nothing's changed by looking. The processors' own parts are the first's.
pub fn peek(c: &Console, a: u32) -> Option<u8> {
    if a >= 0xFFFF_FE00 { Some(c.master.chip.peek(a & 0x1FF, c.master.cache.control)) } else if a >> 29 < 2 { c.bus.look(a & 0x7FF_FFFF) } else { None }
}
pub fn is_memory(a: u32) -> bool {
    a >> 29 < 2 && matches!(a >> 20 & 0x7F, 0 | 2 | 3 | 0x20..=0x4F | 0x5A | 0x5C | 0x5E | 0x60..=0x7F)
}

/// A register's value, or something else about the machine. `s_` before it's the second processor's, `m_` the first's.
pub fn register(c: &Console, slave: bool, n: &str) -> Option<u32> {
    let l = n.to_lowercase();
    if let Some(r) = l.strip_prefix("s_") {
        return register(c, true, r);
    }
    if let Some(r) = l.strip_prefix("m_") {
        return register(c, false, r);
    }
    let z = c.cpu(slave);
    if let Some(i) = l.strip_prefix('r').and_then(|i| i.parse::<usize>().ok()).filter(|i| *i < 16) {
        return Some(z.r[i]);
    }
    let k = &c.bus.scsp.cpu;
    if let Some([w @ (b'd' | b'a'), i @ b'0'..=b'7']) = l.strip_prefix("k_").map(str::as_bytes) {
        let i = (i - b'0') as usize;
        return Some(if *w == b'd' { k.d[i] } else { k.a[i] });
    }
    Some(match l.as_str() {
        "pc" => z.pc,
        "sp" => z.r[15],
        "sr" => z.sr(),
        "pr" => z.pr,
        "gbr" => z.gbr,
        "vbr" => z.vbr,
        "mach" => z.mach,
        "macl" => z.macl,
        "t" => z.t as u32,
        "s" => z.s as u32,
        "q" => z.q as u32,
        "m" => z.m as u32,
        "imask" => z.mask as u32,
        "frame" => c.bus.frames as u32,
        "scanline" => c.bus.y as u32,
        "vblank" => c.bus.vblank() as u32,
        "cycles" => c.now as u32,
        "k_pc" => k.pc,
        "k_sr" => k.sr() as u32,
        _ => return None,
    })
}

pub fn set_register(c: &mut Console, slave: bool, n: &str, v: u32) -> bool {
    let l = n.to_lowercase();
    if let Some(r) = l.strip_prefix("s_") {
        return set_register(c, true, r, v);
    }
    if let Some(r) = l.strip_prefix("m_") {
        return set_register(c, false, r, v);
    }
    if let Some([w @ (b'd' | b'a'), i @ b'0'..=b'7']) = l.strip_prefix("k_").map(str::as_bytes) {
        let (i, k) = ((i - b'0') as usize, &mut c.bus.scsp.cpu);
        *if *w == b'd' { &mut k.d[i] } else { &mut k.a[i] } = v;
        return true;
    }
    let z = c.cpu_mut(slave);
    if let Some(i) = l.strip_prefix('r').and_then(|i| i.parse::<usize>().ok()).filter(|i| *i < 16) {
        z.r[i] = v;
        return true;
    }
    let on = v != 0;
    match l.as_str() {
        // (Somewhere new to go wakes it up.)
        "pc" => {
            z.sleeping = false;
            z.jump(v & !1);
        }
        "sp" => z.r[15] = v,
        "sr" => {
            z.set_sr(v);
            z.attend();
        }
        "pr" => z.pr = v,
        "gbr" => z.gbr = v,
        "vbr" => z.vbr = v,
        "mach" => z.mach = v,
        "macl" => z.macl = v,
        "t" => z.t = on as _,
        "s" => z.s = on as _,
        "q" => z.q = on as _,
        "m" => z.m = on as _,
        _ => return false,
    }
    true
}

pub struct CallFrame {
    pub pc: u32,
    /// Where on the stack it was kept, or the top of it.
    pub sp: u32,
    /// What was called: 0 if it can't be told.
    pub function: u32,
}

/// What a call four bytes before an address calls: 0 if that was in a register.
fn call_before(c: &Console, ret: u32) -> Option<u32> {
    if ret & 1 != 0 || !is_memory(ret) || ret & 0x7FF_FFFF < 8 {
        return None;
    }
    let at = ret.wrapping_sub(4);
    let op = read(c, at, 2);
    if op >> 12 == 0xB {
        return Some(ret.wrapping_add(((op << 20) as i32 >> 19) as u32));
    }
    if op & 0xF0FF == 0x0003 {
        return Some(0);
    }
    if op & 0xF0FF == 0x400B {
        // (It was most likely fetched just before.)
        let n = op >> 8 & 15;
        for back in 1..8 {
            let w = read(c, at.wrapping_sub(back * 2), 2);
            if w >> 8 == 0xD0 | n {
                return Some(read(c, (at.wrapping_sub(back * 2).wrapping_add(4) & !3).wrapping_add((w & 255) * 4), 4));
            }
            if w >> 8 & 15 == n && w >> 12 != 0xC && w >> 12 != 8 {
                break;
            }
        }
        return Some(0);
    }
    None
}

/// Whether the routine an address is in has put its return address on the stack by then.
fn keeps_return(c: &Console, pc: u32) -> bool {
    for back in 1..2048u32 {
        let at = pc.wrapping_sub(back * 2);
        if !is_memory(at) {
            break;
        }
        match read(c, at, 2) {
            0x4F22 => return true,
            // The end of whatever's before it (and there's one after an end that's in its middle).
            0x000B | 0x002B if back > 1 => return false,
            _ => {}
        }
    }
    false
}

/// The calls that led here: PR, if it's still what it was, and then what's on the stack that comes just after a call.
pub fn call_stack(c: &Console, slave: bool) -> Vec<CallFrame> {
    let z = c.cpu(slave);
    let mut out = vec![CallFrame { pc: z.pc, sp: z.r[15], function: 0 }];
    if !keeps_return(c, z.pc) {
        if let Some(f) = call_before(c, z.pr) {
            out[0].function = f;
            out.push(CallFrame { pc: z.pr.wrapping_sub(4), sp: z.r[15], function: 0 });
        }
    }
    let mut sp = z.r[15] & !3;
    let end = sp.saturating_add(4096);
    while sp < end && out.len() < 40 && is_memory(sp) {
        if let Some(f) = call_before(c, read(c, sp, 4)) {
            out.last_mut().unwrap().function = f;
            out.push(CallFrame { pc: read(c, sp, 4).wrapping_sub(4), sp: sp + 4, function: 0 });
        }
        sp += 4;
    }
    out
}

/// Something memory was used for that a breakpoint's watching.
struct Use {
    who: String,
    address: u32,
    size: u32,
    write: bool,
    value: u32,
    was: Option<u32>,
}

impl Debugger {
    pub fn add(&mut self, kind: Kind, address: u32, length: u32) -> &mut Breakpoint {
        let id = self.next_id;
        self.next_id += 1;
        self.breakpoints.push(Breakpoint { id, kind, address, length: length.max(1), condition: String::new(), log: String::new(), ignore: 0, hits: 0, enabled: true, cpu: None });
        self.breakpoints.last_mut().unwrap()
    }

    /// Call after changing the breakpoints.
    pub fn refresh(&mut self, b: &mut Bus) {
        self.marked.clear();
        self.ranges.clear();
        (self.any_execute, self.any_interrupt, self.any_crash, self.any_line, self.any_watch) = (false, false, false, false, false);
        for p in self.breakpoints.iter().filter(|b| b.enabled) {
            match p.kind {
                Kind::Execute => {
                    self.any_execute = true;
                    let from = names::fold(p.address);
                    if p.length <= 1024 {
                        self.marked.extend(from..from + p.length);
                    } else {
                        self.ranges.push((from, p.length));
                    }
                }
                Kind::Interrupt => self.any_interrupt = true,
                Kind::Crash => self.any_crash = true,
                Kind::Scanline => self.any_line = true,
                Kind::Read | Kind::Write | Kind::Access => self.any_watch = true,
            }
        }
        b.watching = self.any_watch;
        b.seen.clear();
        self.line_was = b.y;
    }

    pub fn active(&self) -> bool {
        self.any_execute || self.any_interrupt || self.any_crash || self.any_line || self.any_watch || self.goal.is_some() || self.trace_on || self.profile_on
    }

    pub fn write_log(&mut self, at: u64, text: String) {
        self.log_total += 1;
        self.log.push_back(LogLine { number: self.log_total, at, text });
        if self.log.len() > 10_000 {
            self.log.pop_front();
        }
    }

    /// `Console::run`, watching.
    pub fn run(&mut self, c: &mut Console, target: u64, symbols: &Symbols) -> Stop {
        self.reason = None;
        let mut frames = c.bus.frames;
        while c.time() < target {
            let who = c.next();
            if who != Who::Nobody && !c.cpu(who == Who::Slave).sleeping && (self.pass.is_none() || self.pass != Some(c.moment())) {
                if let Some(r) = self.before(c, symbols, who == Who::Slave) {
                    self.reason = Some(r);
                    self.goal = None;
                    self.slave = who == Who::Slave;
                    return Stop::Debugger;
                }
            }
            if self.step(c, symbols) {
                self.goal = None;
                return Stop::Debugger;
            }
            if matches!(self.goal, Some(Goal::Scanline(line, after)) if c.bus.y == line && c.bus.line_at > after) {
                return self.reached("a scanline");
            }
            if c.bus.frames != frames {
                frames = c.bus.frames;
                if matches!(self.goal, Some(Goal::Frame(n)) if frames >= n) {
                    return self.reached("a frame");
                }
                return Stop::Frame;
            }
        }
        Stop::Done
    }

    fn reached(&mut self, what: &str) -> Stop {
        self.goal = None;
        self.reason = Some(stepped(&format!("Stepped to {what}.")));
        Stop::Debugger
    }

    /// Sees whether any breakpoint of a kind that `suits` stops it.
    fn any(&mut self, c: &Console, symbols: &Symbols, slave: bool, text: &str, suits: impl Fn(&Breakpoint) -> bool) -> bool {
        for n in 0..self.breakpoints.len() {
            if self.breakpoints[n].enabled && self.breakpoints[n].cpu.is_none_or(|x| x == slave) && suits(&self.breakpoints[n]) {
                if let Some(r) = self.hit(n, c, symbols, slave, text) {
                    self.reason = Some(r);
                    return true;
                }
            }
        }
        false
    }

    /// One instruction, recorded. True if something in it should stop the machine.
    fn step(&mut self, c: &mut Console, symbols: &Symbols) -> bool {
        let next = c.next();
        let slave = next == Who::Slave;
        let z = c.cpu(slave);
        let (pc, at, sp) = (z.pc, z.now, z.r[15]);
        let (instructions, interrupts, crashes) = (z.instructions, z.interrupts, z.crashes);
        let asleep = z.sleeping;
        let followed = slave == self.slave && next != Who::Nobody;
        let over = followed && matches!(self.goal, Some(Goal::Line { over: true, away: None, .. }));
        let op = if self.trace_on || over || self.any_watch { read(c, pc, 2) as u16 } else { 0 };
        let uses = if self.any_watch && next != Who::Nobody { self.watched(c, slave, op) } else { None };
        c.step();
        if next != Who::Nobody {
            let z = c.cpu(slave);
            let ran = z.instructions != instructions;
            let took = z.interrupts != interrupts;
            if self.profile_on && ran {
                let e = self.profile.entry(pc).or_insert((0, 0));
                *e = (e.0 + z.now - at, e.1.saturating_add(1));
            }
            if self.trace_on && ran {
                if self.trace.len() >= self.trace_size {
                    self.trace.pop_front();
                }
                self.trace.push_back(Traced { slave, pc, op, at, r: z.r, pr: z.pr, sr: z.sr() });
            }
            if let (Some(mut u), true) = (uses, ran) {
                if u.write {
                    u.value = read(c, u.address, u.size);
                }
                if self.used(c, symbols, slave, pc, &u) {
                    self.slave = slave;
                    return true;
                }
            }
            let z = c.cpu(slave);
            if self.any_interrupt && took {
                let v = z.vector;
                let text = format!("{} at {}", vector(v, slave), symbols.name(pc));
                if self.any(c, symbols, slave, &text, |b| b.kind == Kind::Interrupt && (b.address == 0 || b.address == v as u32)) {
                    self.slave = slave;
                    return true;
                }
            }
            if self.any_crash && z.crashes != crashes {
                let v = z.vector;
                let text = format!("{} at {}", vector(v, slave), symbols.name(pc));
                if self.any(c, symbols, slave, &text, |b| b.kind == Kind::Crash && (b.address == 0 || b.address == v as u32)) {
                    self.slave = slave;
                    return true;
                }
            }
            if followed {
                match &mut self.goal {
                    // (Being asleep is all one step, however long it is.)
                    Some(Goal::Instructions(n)) if ran || took || asleep && !c.cpu(slave).sleeping => {
                        *n = n.saturating_sub(1);
                        if *n == 0 {
                            self.reason = Some(stepped("Stepped."));
                            return true;
                        }
                    }
                    Some(Goal::Interrupt(n)) if c.cpu(slave).interrupts > *n => {
                        self.reason = Some(stepped("Stepped to an interrupt."));
                        return true;
                    }
                    Some(Goal::Line { over: true, away: away @ None, .. }) if ran || took => {
                        if took {
                            *away = Some((pc, sp));
                        } else if disasm::disassemble(op, pc, &|_| None).is_call {
                            *away = Some((pc.wrapping_add(4), sp));
                        }
                    }
                    _ => {}
                }
            }
        }
        if !c.bus.seen.is_empty() {
            for s in std::mem::take(&mut c.bus.seen) {
                let u = Use { who: s.who.into(), address: s.address, size: s.size, write: s.write, value: s.value, was: None };
                if self.used(c, symbols, self.slave, pc, &u) {
                    return true;
                }
            }
        }
        if self.any_line {
            let line = c.bus.y;
            if line != self.line_was {
                self.line_was = line;
                let text = format!("The picture got to line {line}, at {}", symbols.name(c.cpu(self.slave).pc));
                if self.any(c, symbols, self.slave, &text, |b| b.kind == Kind::Scanline && (b.address..b.address.saturating_add(b.length)).contains(&(line as u32))) {
                    return true;
                }
            }
        }
        false
    }

    /// What the instruction about to run will use, if that's being watched.
    fn watched(&self, c: &Console, slave: bool, op: u16) -> Option<Use> {
        let z = c.cpu(slave);
        let (address, size, write) = disasm::access(op, &z.r, z.gbr)?;
        self.breakpoints.iter().any(|b| b.enabled && touches(b, address, size, write)).then(|| {
            let v = read(c, address, size);
            Use { who: String::new(), address, size, write, value: v, was: Some(v) }
        })
    }
    fn used(&mut self, c: &Console, symbols: &Symbols, slave: bool, pc: u32, u: &Use) -> bool {
        if !self.breakpoints.iter().any(|b| b.enabled && touches(b, u.address, u.size, u.write)) {
            return false;
        }
        self.any(c, symbols, slave, &tell(symbols, pc, slave, u), |b| touches(b, u.address, u.size, u.write))
    }

    /// Whether to stop before the instruction a processor's about to do.
    #[inline(always)]
    fn before(&mut self, c: &Console, symbols: &Symbols, slave: bool) -> Option<Reason> {
        let z = c.cpu(slave);
        let pc = z.pc;
        if slave == self.slave && !z.in_slot() {
            match &mut self.goal {
                Some(Goal::At { pc: to, sp }) if z.r[15] >= *sp && names::fold(pc) == names::fold(*to) => return Some(stepped("Stepped.")),
                Some(Goal::Line { file, line, away, .. }) => {
                    if away.is_some_and(|(to, sp)| pc == to && z.r[15] >= sp) {
                        *away = None;
                    }
                    if away.is_none() && symbols.line(pc).is_some_and(|(f, l)| l != *line || f != file) {
                        return Some(stepped("Stepped."));
                    }
                }
                _ => {}
            }
        }
        if self.any_execute {
            let at = names::fold(pc);
            if self.is_marked(at) && self.any(c, symbols, slave, &format!("{} reached {}", person(slave), symbols.name(pc)), |b| b.kind == Kind::Execute && at.wrapping_sub(names::fold(b.address)) < b.length) {
                return self.reason.take();
            }
        }
        None
    }
    fn is_marked(&self, at: u32) -> bool {
        self.marked.contains(&at) || self.ranges.iter().any(|r| at.wrapping_sub(r.0) < r.1)
    }

    /// A breakpoint's been met: whether it stops.
    fn hit(&mut self, n: usize, c: &Console, symbols: &Symbols, slave: bool, text: &str) -> Option<Reason> {
        let view = View { c, slave, symbols };
        let b = &mut self.breakpoints[n];
        if !b.condition.is_empty() {
            match expr::eval(&b.condition, &view) {
                Ok(0) => return None,
                Ok(_) => {}
                Err(e) => return Some(Reason { kind: "breakpoint".into(), text: format!("{text}, but its condition doesn’t work: {e}"), breakpoint: Some(b.id) }),
            }
        }
        b.hits += 1;
        if b.hits <= b.ignore {
            return None;
        }
        if !b.log.is_empty() {
            let line = expr::format(&b.log, &view);
            self.write_log(c.time(), line);
            return None;
        }
        Some(Reason { kind: "breakpoint".into(), text: text.into(), breakpoint: Some(b.id) })
    }

    /// Whether a plain breakpoint would stop here: for running backwards, so nothing's counted or logged.
    /// Asked before each instruction; what that would use is told of then, too.
    pub fn would_stop(&self, c: &mut Console, symbols: &Symbols) -> Option<(u32, bool, String)> {
        let who = c.next();
        let seen = std::mem::take(&mut c.bus.seen);
        let c = &*c;
        let slave = who == Who::Slave;
        let view = View { c, slave, symbols };
        let ok = |b: &Breakpoint| b.enabled && b.cpu.is_none_or(|x| x == slave) && b.log.is_empty() && (b.condition.is_empty() || expr::eval(&b.condition, &view).is_ok_and(|v| v != 0));
        for s in &seen {
            if let Some(b) = self.breakpoints.iter().find(|b| touches(b, s.address, s.size, s.write) && ok(b)) {
                let u = Use { who: s.who.into(), address: s.address, size: s.size, write: s.write, value: s.value, was: None };
                return Some((b.id, self.slave, tell(symbols, 0, slave, &u)));
            }
        }
        if who == Who::Nobody || c.cpu(slave).sleeping {
            return None;
        }
        let pc = c.cpu(slave).pc;
        if self.any_execute {
            let at = names::fold(pc);
            if self.is_marked(at) {
                if let Some(b) = self.breakpoints.iter().find(|b| b.kind == Kind::Execute && at.wrapping_sub(names::fold(b.address)) < b.length && ok(b)) {
                    return Some((b.id, slave, format!("Went back to {}", symbols.name(pc))));
                }
            }
        }
        if self.any_watch {
            if let Some(u) = self.watched(c, slave, read(c, pc, 2) as u16) {
                if let Some(b) = self.breakpoints.iter().find(|b| touches(b, u.address, u.size, u.write) && ok(b)) {
                    return Some((b.id, slave, format!("Went back to where {} is about to {} {}", symbols.name(pc), if u.write { "write to" } else { "read" }, symbols.name(u.address))));
                }
            }
        }
        None
    }
}

fn touches(b: &Breakpoint, address: u32, size: u32, write: bool) -> bool {
    let suits = match b.kind { Kind::Read => !write, Kind::Write => write, Kind::Access => true, _ => false };
    suits && {
        let (from, at) = (names::fold(b.address), names::fold(address));
        at < from.saturating_add(b.length) && from < at.saturating_add(size)
    }
}
fn stepped(t: &str) -> Reason {
    Reason { kind: "step".into(), text: t.into(), breakpoint: None }
}
fn person(slave: bool) -> &'static str {
    if slave { "The second processor" } else { "The first processor" }
}
fn tell(symbols: &Symbols, pc: u32, slave: bool, u: &Use) -> String {
    let from = if !u.who.is_empty() { u.who.clone() } else if slave { format!("{} (second processor)", symbols.name(pc)) } else { symbols.name(pc) };
    let to = symbols.name(u.address);
    let w = u.size as usize * 2;
    match u.was {
        _ if !u.write => format!("{from} read 0x{:0w$X} from {to}", u.value),
        Some(was) => format!("{from} wrote 0x{:0w$X} to {to} (it was 0x{was:0w$X})", u.value),
        None => format!("{from} wrote 0x{:0w$X} to {to}", u.value),
    }
}
/// Seconds, for a time.
pub fn seconds(at: u64) -> f64 {
    at as f64 / HZ as f64
}
