//! A console with its debugger, its last minute, and its symbols: what an
//! app, an agent or the command line drives. Anything that isn't needed
//! every frame is a named command, in and out as JSON.

use crate::asm::{self, PROGRAM};
use crate::backup;
use crate::bios::{self, Loaded};
use crate::bus::{BACKUP, CartKind};
use crate::console::{Console, HZ, Moment, Stop};
use crate::debug::{self, Breakpoint, CPUS, Debugger, Goal, KINDS, Kind, Reason, SOURCES, View};
use crate::disc::{self, Disc, Entry, Region};
use crate::rewind::{Input, Rewinder};
use crate::sh2::disasm;
use crate::smpc::{BUTTONS, Device, MOUSE_BUTTONS};
use crate::symbols::Symbols;
use crate::vdp2::WIDEST;
use crate::{elf, expr, inspect, m68k, names, png};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

struct Kept {
    state: Vec<u8>,
    disc: Option<Arc<Disc>>,
    at: u64,
}

pub struct Session {
    pub console: Console,
    pub debug: Debugger,
    pub rewind: Rewinder,
    pub symbols: Symbols,
    snapshots: BTreeMap<String, Kept>,
    /// The names of what's in a program that was assembled, which come back if symbols are cleared.
    source: Option<asm::Program>,
    /// The picture, one line straight after another.
    packed: Vec<u32>,
}

type Answer = Result<Value, String>;

/// Whether a file's a program to be assembled, by its name.
fn is_source(p: &Path) -> bool {
    p.extension().is_some_and(|e| ["s", "asm", "src", "sh2"].iter().any(|x| e.eq_ignore_ascii_case(x)))
}
/// Whether a file's a "disc", or a "program" that goes straight into memory.
pub fn kind(p: &Path) -> &'static str {
    let is = |x: &str| p.extension().is_some_and(|e| e.eq_ignore_ascii_case(x));
    if is_source(p) || is("elf") {
        return "program";
    }
    // (A .bin's either. A program's small, and doesn't start as a disc does.)
    let small = std::fs::metadata(p).is_ok_and(|m| m.len() < 1 << 20);
    if is("bin") && small && !p.with_extension("cue").exists() && std::fs::read(p).is_ok_and(|b| !crate::disc::looks_like(&b)) { "program" } else { "disc" }
}
/// A program from a file: source, ELF, or just bytes, which go where a disc's first file would.
fn program(p: &Path, at: u32) -> Result<(Loaded, Option<asm::Program>), String> {
    if is_source(p) {
        let made = asm::assemble_file(p, &expr::Nothing)?;
        return Ok((Loaded { parts: vec![(made.at, made.bytes()?)], start: made.start() }, Some(made)));
    }
    let b = std::fs::read(p).map_err(|e| e.to_string())?;
    if b.starts_with(b"\x7FELF") {
        let e = elf::parse(&b)?;
        return Ok((Loaded { parts: e.parts, start: e.entry }, None));
    }
    if b.is_empty() || b.len() > (1 << 20) - 0x4000 {
        return Err("That isn’t a program for a Saturn: it’s too big, or there’s nothing in it.".into());
    }
    Ok((Loaded { parts: vec![(at, b)], start: at }, None))
}

impl Session {
    /// With someone's own BIOS; or with nothing, ours.
    pub fn new(rom: &[u8]) -> Result<Session, String> {
        if !rom.is_empty() && !bios::valid(rom) {
            return Err(format!("That isn’t a Saturn’s BIOS: it should be 512 KB, and this is {} KB.", rom.len() >> 10));
        }
        let mut console = Console::new((!rom.is_empty()).then(|| rom.to_vec()), Region::America);
        backup::format(&mut console.bus.backup);
        Ok(Session { symbols: Symbols::new(rom.is_empty()), console, debug: Debugger::default(), rewind: Rewinder::default(), snapshots: BTreeMap::new(), source: None, packed: vec![] })
    }

    /// Runs for up to so many clocks, or until a frame ends or the debugger stops it.
    pub fn run(&mut self, clocks: u64) -> Stop {
        let c = &mut self.console;
        self.rewind.truncate(c.moment());
        self.rewind.capture_if_due(c);
        let target = c.time() + clocks;
        if !self.debug.active() {
            return c.run(target);
        }
        let stop = self.debug.run(c, target, &self.symbols);
        if stop == Stop::Debugger {
            c.settle();
            // Going on from here doesn't stop here again.
            self.debug.pass = Some(c.moment());
        }
        stop
    }

    /// The picture as it is now, and how wide and tall.
    pub fn picture(&mut self) -> (&[u32], usize, usize) {
        let v = &self.console.bus.vdp2;
        self.packed.clear();
        for y in 0..v.height {
            self.packed.extend(v.picture[y * WIDEST..][..v.width].iter().map(|p| p | 0xFF00_0000));
        }
        (&self.packed, v.width, v.height)
    }

    pub fn input(&mut self, port: usize, kind: u8, buttons: u16, sticks: [u8; 4], moved: [i16; 2]) {
        if port < 2 {
            self.rewind.input(&mut self.console, Input { at: Moment::default(), port, kind: kind.min(3), buttons, sticks, moved });
        }
    }

    /// Something from outside changed the machine: the past before it still leads up to it, but doesn't lead past it.
    fn changed(&mut self) {
        self.rewind.truncate(self.console.moment());
        self.rewind.capture(&mut self.console, true);
        self.debug.refresh(&mut self.console.bus);
    }
    /// It's a different machine now: there's no past.
    fn restarted(&mut self) {
        self.rewind.reset();
        self.debug.goal = None;
        self.debug.pass = None;
        self.debug.slave = false;
        self.debug.trace.clear();
        self.debug.refresh(&mut self.console.bus);
    }

    pub fn load_state(&mut self, data: &[u8]) -> Result<(), String> {
        // (Who's plugged in now matters more than who was; and these numbers mustn't go back, or a file mightn't be written.)
        let b = &self.console.bus;
        let (ports, writes) = (b.smpc.ports, (b.backup_writes, b.cart_writes));
        self.console.load_state(data)?;
        let b = &mut self.console.bus;
        for (p, was) in b.smpc.ports.iter_mut().zip(ports) {
            if p.device != was.device {
                *p = was;
            }
        }
        (b.backup_writes, b.cart_writes) = (writes.0 + 1, writes.1 + 1);
        self.restarted();
        Ok(())
    }

    /// A backup memory's contents: the console's own (0), or a cartridge's (1). No bytes takes the cartridge out.
    pub fn insert_card(&mut self, slot: usize, data: Vec<u8>) -> bool {
        let b = &mut self.console.bus;
        match (slot, data.len()) {
            (0, BACKUP) => b.backup = data,
            (1, 0) => b.set_cart(CartKind::Nothing, None),
            (1, n) if n == CartKind::Backup.size() => b.set_cart(CartKind::Backup, Some(data)),
            _ => return false,
        }
        self.changed();
        true
    }
    pub fn card(&self, slot: usize) -> Option<&[u8]> {
        let b = &self.console.bus;
        inspect::has_backup(&self.console, slot).then(|| if slot == 0 { &b.backup[..] } else { &b.cart[..] })
    }
    pub fn card_writes(&self, slot: usize) -> u64 {
        let b = &self.console.bus;
        if slot == 0 { b.backup_writes } else { b.cart_writes }
    }

    pub fn peek(&self, a: u32, out: &mut [u8]) {
        for (i, b) in out.iter_mut().enumerate() {
            *b = debug::peek(&self.console, a.wrapping_add(i as u32)).unwrap_or(0);
        }
    }

    // MARK: Going back

    /// Steps back one instruction, of the processor that's being followed.
    fn back(&mut self) -> bool {
        let now = self.console.moment();
        let slave = self.debug.slave;
        // Most likely it's not long ago; but it may have been asleep.
        for within in [2000, 1 << 20, u64::MAX] {
            let mut end = now;
            while let Some(from) = self.rewind.before(end) {
                let start = self.rewind.snapshots[from].moment;
                let mut last = None;
                self.rewind.replay(&mut self.console, from, now.now.saturating_sub(within), |c| {
                    let at = c.moment();
                    if at >= end {
                        return true;
                    }
                    if c.next() == (if slave { crate::console::Who::Slave } else { crate::console::Who::Master }) && !c.cpu(slave).sleeping {
                        last = Some(at);
                    }
                    false
                });
                if let Some(at) = last {
                    return self.go_to(at);
                }
                if start.now < now.now.saturating_sub(within) {
                    break;
                }
                end = start;
            }
        }
        self.go_to(now);
        false
    }

    fn arrived(&mut self) {
        self.console.settle();
        self.debug.pass = Some(self.console.moment());
        self.debug.goal = None;
        self.debug.refresh(&mut self.console.bus);
    }
    fn go_to(&mut self, at: Moment) -> bool {
        let ok = self.rewind.go_to(&mut self.console, at);
        if ok {
            self.arrived();
        }
        ok
    }
    fn go_to_time(&mut self, at: u64) -> bool {
        let ok = self.rewind.go_to_time(&mut self.console, at);
        if ok {
            self.arrived();
        }
        ok
    }

    /// Runs backwards to the last time a breakpoint would have stopped it.
    fn reverse_continue(&mut self) -> Option<Reason> {
        let now = self.console.moment();
        let mut end = now;
        while let Some(from) = self.rewind.before(end) {
            let mut found = None;
            let (debug, symbols) = (&self.debug, &self.symbols);
            self.console.bus.watching = true;
            self.rewind.replay(&mut self.console, from, 0, |c| {
                let at = c.moment();
                if at >= end {
                    return true;
                }
                if let Some(hit) = debug.would_stop(c, symbols) {
                    found = Some((at, hit));
                }
                false
            });
            if let Some((at, (id, slave, text))) = found {
                self.go_to(at);
                self.debug.slave = slave;
                return Some(Reason { kind: "breakpoint".into(), text, breakpoint: Some(id) });
            }
            end = self.rewind.snapshots[from].moment;
        }
        self.go_to(now);
        None
    }

    // MARK: Commands

    pub fn command(&mut self, name: &str, a: &Value) -> Answer {
        let c = &mut self.console;
        match name {
            "status" => Ok(self.status()),
            "registers" => {
                let slave = self.which(a)?;
                Ok(inspect::registers(&self.console, slave))
            }
            "hardware" => Ok(inspect::hardware(c)),
            "sprites" => Ok(inspect::sprites(c, a["max"].as_u64().unwrap_or(512).clamp(1, 8192) as usize)),
            // Which processor's followed: whose registers and steps they are, unless it's said.
            "follow" => {
                self.debug.slave = self.which(a)?;
                Ok(self.place())
            }
            "set_register" => {
                let v = self.number(a, "value")?;
                let n = text(a, "name")?;
                let slave = self.which(a)?;
                if !debug::set_register(&mut self.console, slave, n, v) {
                    return Err(format!("There’s no register called “{n}”."));
                }
                self.changed();
                Ok(json!({"name": n, "value": v}))
            }
            "peek" => {
                let at = self.number(a, "address")?;
                let n = (self.number_or(a, "length", 256)? as usize).min(1 << 20);
                let mut b = vec![0; n];
                self.peek_in(a["space"].as_str().unwrap_or("cpu"), at, &mut b)?;
                Ok(json!({"address": at, "hex": hex(&b)}))
            }
            "poke" => {
                let at = self.number(a, "address")?;
                let b = self.bytes(a)?;
                self.poke_in(a["space"].as_str().unwrap_or("cpu"), at, &b)?;
                Ok(json!({"address": at, "written": b.len()}))
            }
            "search" => self.search(a),
            "disassemble" => self.disassemble(a),
            "assemble" => {
                let at = self.number(a, "address")?;
                let view = View { c: &self.console, slave: self.debug.slave, symbols: &self.symbols };
                let p = asm::assemble(text(a, "source")?, "", at, true, &view)?;
                let write = flag(a, "write");
                if write {
                    if let Some(l) = p.lines.iter().find(|l| !l.bytes.is_empty() && !debug::is_memory(l.address)) {
                        return Err(format!("There’s no memory at 0x{:08X}.", l.address));
                    }
                    for l in &p.lines {
                        self.put(l.address, &l.bytes);
                    }
                    self.changed();
                }
                let out: Vec<Value> = p.lines.iter().filter(|l| !l.bytes.is_empty()).map(|l| json!({"address": l.address, "hex": hex(&l.bytes), "source": l.source})).collect();
                let labels: BTreeMap<&str, u32> = p.labels.iter().filter(|l| l.2).map(|l| (l.0.as_str(), l.1)).collect();
                let bytes: usize = p.lines.iter().map(|l| l.bytes.len()).sum();
                Ok(json!({"lines": out, "labels": labels, "bytes": bytes, "written": write}))
            }
            "evaluate" => {
                let v = expr::eval(text(a, "expression")?, &View { c, slave: self.debug.slave, symbols: &self.symbols })? as u32;
                Ok(json!({"value": v, "signed": v as i32, "symbol": self.symbols.describe(v)}))
            }
            "call_stack" => {
                let frames = debug::call_stack(c, self.debug.slave);
                Ok(frames.iter().map(|f| {
                    let l = self.symbols.line(f.pc);
                    json!({"pc": f.pc, "function": f.function, "sp": f.sp, "name": self.symbols.describe(f.pc), "file": l.map(|l| l.0), "line": l.map(|l| l.1)})
                }).collect())
            }
            "breakpoints" => Ok(self.debug.breakpoints.iter().map(|b| self.describe(b)).collect()),
            "add_breakpoint" => self.add_breakpoint(a),
            "update_breakpoint" => {
                let id = a["id"].as_u64().ok_or("Which one? It needs an “id”.")? as u32;
                self.check(a)?;
                let b = self.debug.breakpoints.iter_mut().find(|b| b.id == id).ok_or(format!("There’s no breakpoint {id}."))?;
                set(b, a);
                self.debug.refresh(&mut self.console.bus);
                let b = self.debug.breakpoints.iter().find(|b| b.id == id).unwrap();
                Ok(self.describe(b))
            }
            "delete_breakpoint" => {
                let before = self.debug.breakpoints.len();
                match a["id"].as_u64() {
                    Some(id) => self.debug.breakpoints.retain(|b| b.id != id as u32),
                    None if flag(a, "all") => self.debug.breakpoints.clear(),
                    None => return Err("Which one? It needs an “id”, or “all”.".into()),
                }
                self.debug.refresh(&mut self.console.bus);
                Ok(json!({"deleted": before - self.debug.breakpoints.len()}))
            }
            "step" => self.step(a),
            "cancel_step" => {
                self.debug.goal = None;
                Ok(Value::Null)
            }
            "stop_reason" => Ok(self.debug.reason.as_ref().map_or(Value::Null, reason)),
            "back" => {
                let n = self.number_or(a, "count", 1)?.clamp(1, 1000);
                let mut done = 0;
                while done < n && self.back() {
                    done += 1;
                }
                if done == 0 {
                    return Err("There’s nothing further back.".into());
                }
                Ok(self.place())
            }
            "reverse_continue" => match self.reverse_continue() {
                Some(r) => {
                    let mut p = self.place();
                    p["reason"] = reason(&r);
                    Ok(p)
                }
                None => Err("None of the breakpoints was met in the time there is to go back over.".into()),
            },
            "rewind" => {
                let s = a["seconds"].as_f64().unwrap_or(1.0).max(0.0);
                let at = c.time().saturating_sub((s * HZ as f64) as u64);
                let at = at.max(self.rewind.oldest().ok_or("There’s nothing to go back to.")?);
                self.go_to_time(at);
                Ok(self.place())
            }
            "go_to" => {
                let at = a["at"].as_u64().ok_or("It needs a time, “at”.")?;
                if !self.go_to_time(at) {
                    return Err("That’s too long ago.".into());
                }
                Ok(self.place())
            }
            "timeline" => {
                let s: Vec<u64> = self.rewind.snapshots.iter().map(|s| s.at).collect();
                Ok(json!({"now": c.time(), "snapshots": s, "bytes": self.rewind.bytes(), "hz": HZ}))
            }
            "trace" => self.trace(a),
            "profile" => self.profile(a),
            "log" => {
                let since = a["since"].as_u64().unwrap_or(0);
                let hz = HZ as f64;
                let lines: Vec<Value> = self.debug.log.iter().filter(|l| l.number > since).map(|l| json!({"number": l.number, "seconds": l.at as f64 / hz, "text": l.text})).collect();
                Ok(json!({"lines": lines, "last": self.debug.log_total}))
            }
            "clear_log" => {
                self.debug.log.clear();
                Ok(Value::Null)
            }
            "load_symbols" => {
                if flag(a, "replace") {
                    self.symbols.clear();
                }
                let (symbols, lines) = self.symbols.load(Path::new(text(a, "path")?))?;
                Ok(json!({"symbols": symbols, "lines": lines, "total": self.symbols.len(), "files": self.symbols.files.len()}))
            }
            "clear_symbols" => {
                self.symbols.clear();
                if let Some(p) = &self.source {
                    self.symbols.take(p);
                }
                Ok(Value::Null)
            }
            "add_symbol" => {
                let at = self.number(a, "address")?;
                self.symbols.add(text(a, "name")?, at);
                Ok(json!({"address": at}))
            }
            "find_symbols" => {
                let max = self.number_or(a, "max", 100)? as usize;
                let found = self.symbols.search(a["text"].as_str().unwrap_or(""), max);
                Ok(found.iter().map(|s| json!({"name": s.0, "address": s.1})).collect())
            }
            "source_line" => {
                let at = self.number(a, "address")?;
                Ok(self.symbols.line(at).map_or(Value::Null, |(f, l)| json!({"file": f, "line": l})))
            }
            "line_address" => {
                let l = self.symbols.line_address(text(a, "file")?, self.number(a, "line")?);
                Ok(l.map_or(Value::Null, |(at, line)| json!({"address": at, "line": line})))
            }
            "source_files" => Ok(json!(self.symbols.files)),
            "power_cycle" => {
                self.cycled();
                Ok(self.place())
            }
            "reset" => {
                c.reset();
                self.restarted();
                Ok(self.place())
            }
            "insert_disc" => {
                let d = Disc::open(Path::new(text(a, "path")?))?;
                let info = inspect::disc(&d);
                self.disc_in(Some(Arc::new(d)), flag(a, "restart"));
                Ok(info)
            }
            "eject_disc" => {
                self.disc_in(None, flag(a, "restart"));
                Ok(Value::Null)
            }
            "load_program" => {
                let p = Path::new(text(a, "path")?);
                let at = self.number_or(a, "address", PROGRAM)?;
                let (made, source) = program(p, at)?;
                let start = made.start;
                let c = &mut self.console;
                c.bus.program = Some(Arc::new(made));
                c.bus.cd.insert(None);
                self.symbols.clear();
                let mut found = (0, 0);
                match &source {
                    Some(s) => {
                        self.symbols.take(s);
                        found = (self.symbols.len(), s.lines.len());
                    }
                    // ELF has its own; others' may be beside them, called what they're called.
                    None => for f in [p.to_path_buf(), p.with_extension("elf"), p.with_extension("map"), p.with_extension("sym")] {
                        if f.is_file() && (f != p || std::fs::read(&f).is_ok_and(|b| b.starts_with(b"\x7FELF"))) {
                            if let Ok(n) = self.symbols.load(&f) {
                                found = n;
                                break;
                            }
                        }
                    },
                }
                self.source = source;
                self.cycled();
                Ok(json!({"symbols": found.0, "lines": found.1, "entry": start}))
            }
            "disc" => Ok(c.disc().map_or(Value::Null, |d| inspect::disc(d))),
            "disc_files" => files(c.disc().ok_or("There’s no disc in the drive.")?, a["path"].as_str().unwrap_or("")),
            "options" => {
                if let Some(v) = a["fastBoot"].as_bool() {
                    c.bus.hurry = v;
                }
                if let Some(v) = a["discSpeed"].as_u64() {
                    c.bus.cd.speed = v.clamp(1, 32) as u32;
                }
                if let Some(v) = a["mutedVoices"].as_u64() {
                    c.bus.scsp.chip.muted = v as u32;
                }
                if let Some(v) = a["cdMuted"].as_bool() {
                    c.bus.scsp.chip.no_cd = v;
                }
                if let Some(v) = a["hiddenLayers"].as_u64() {
                    c.bus.vdp2.hidden = v as u8 & 0x7F;
                }
                // These two are for when it's next switched on.
                if let Some(v) = a["region"].as_str() {
                    c.wanted = if v == "auto" { None } else { Some(Region::named(v).ok_or(format!("“{v}” isn’t a region: it’s auto, japan, america or europe."))?) };
                }
                if let Some(v) = a["cartridge"].as_str() {
                    let k = CartKind::named(v).ok_or(format!("“{v}” isn’t a cartridge: it’s none, backup, ram1 or ram4."))?;
                    if k != c.bus.cart_kind {
                        let mut d = vec![0; k.size()];
                        if k == CartKind::Backup {
                            backup::format(&mut d);
                        }
                        c.bus.set_cart(k, Some(d));
                        self.changed();
                    }
                }
                if let Some(v) = a["rewind"].as_bool() {
                    self.rewind.enabled = v;
                    if !v {
                        self.rewind.reset();
                    }
                }
                let b = &self.console.bus;
                Ok(json!({
                    "fastBoot": b.hurry, "discSpeed": b.cd.speed, "rewind": self.rewind.enabled, "mutedVoices": b.scsp.chip.muted, "cdMuted": b.scsp.chip.no_cd, "hiddenLayers": b.vdp2.hidden, "cartridge": b.cart_kind.name(),
                    "region": self.console.wanted.map_or("auto".into(), |r| r.name().to_lowercase()),
                }))
            }
            "save_picture" => {
                let (w, _, px) = inspect::picture(c, a["what"].as_str().unwrap_or("screen"), a)?;
                std::fs::write(text(a, "path")?, png::encode(&px, w, 1, 1)).map_err(|e| e.to_string())?;
                Ok(json!({"width": w, "height": px.len() / w.max(1)}))
            }
            "keep" => {
                let n = a["name"].as_str().unwrap_or("snapshot").to_string();
                self.snapshots.insert(n.clone(), Kept { state: c.save_state(), disc: c.disc().cloned(), at: c.time() });
                Ok(json!({"name": n, "seconds": self.console.seconds()}))
            }
            "restore" => {
                let n = a["name"].as_str().unwrap_or("snapshot");
                let k = self.snapshots.get(n).ok_or(format!("There’s no snapshot called “{n}”."))?;
                let (state, disc) = (k.state.clone(), k.disc.clone());
                self.console.bus.cd.disc = disc;
                self.load_state(&state)?;
                Ok(self.place())
            }
            "snapshots" => Ok(self.snapshots.iter().map(|(n, k)| json!({"name": n, "seconds": debug::seconds(k.at)})).collect()),
            "input" => {
                let port = a["port"].as_u64().unwrap_or(1).clamp(1, 2) as usize - 1;
                let p = c.bus.smpc.ports[port];
                let (mut kind, mut buttons, mut sticks) = (p.device, p.buttons, p.sticks);
                if let Some(k) = a["kind"].as_str() {
                    kind = Device::named(k).ok_or(format!("“{k}” isn’t a controller: none, pad, analogue or mouse."))?;
                    if kind != p.device {
                        buttons = 0;
                    }
                }
                if let Some(l) = a["buttons"].as_array() {
                    let names: &[&str] = if kind == Device::Mouse { &MOUSE_BUTTONS } else { &BUTTONS };
                    buttons = l.iter().filter_map(|b| b.as_str()).filter(|b| !b.is_empty()).try_fold(0, |v, b| {
                        names.iter().position(|x| x.eq_ignore_ascii_case(b)).map(|i| v | 1 << i).ok_or(format!("“{b}” isn’t a button. They’re: {}.", names.iter().filter(|n| !n.is_empty()).copied().collect::<Vec<_>>().join(", ")))
                    })?;
                }
                if let Some(s) = a["sticks"].as_array() {
                    for (i, v) in s.iter().take(4).enumerate() {
                        sticks[i] = v.as_u64().unwrap_or(128).min(255) as u8;
                    }
                }
                let by = |k: &str| a[k].as_i64().unwrap_or(0).clamp(-10_000, 10_000) as i16;
                self.input(port, kind as u8, buttons, sticks, [by("dx"), by("dy")]);
                Ok(Value::Null)
            }
            "card" => {
                let slot = slot(a);
                Ok(self.card(slot).map_or(Value::Null, inspect::card))
            }
            "delete_save" => self.on_card(slot(a), |d| if backup::delete(d, text(a, "name")?) { Ok(()) } else { Err("There’s no save called that.".into()) }),
            "format_card" => self.on_card(slot(a), |d| { backup::format(d); Ok(()) }),
            "import_save" => self.on_card(slot(a), |d| backup::import(d, &std::fs::read(text(a, "path")?).map_err(|e| e.to_string())?).map(|_| ())),
            "export_save" => {
                let d = self.card(slot(a)).and_then(|d| backup::export(d, a["name"].as_str().unwrap_or(""))).ok_or("There’s no save called that.")?;
                std::fs::write(text(a, "path")?, &d).map_err(|e| e.to_string())?;
                Ok(json!({"size": d.len()}))
            }
            _ => Err(format!("There’s no “{name}” command.")),
        }
    }

    /// Which processor a command's about: the one being followed, if it doesn't say.
    fn which(&self, a: &Value) -> Result<bool, String> {
        match a["cpu"].as_str() {
            None | Some("") => Ok(self.debug.slave),
            Some(n) => CPUS.iter().position(|c| *c == n).map(|i| i == 1).ok_or(format!("“{n}” isn’t a processor: it’s master or slave.")),
        }
    }
    /// Off and on again.
    fn cycled(&mut self) {
        self.console.power_cycle();
        self.symbols.with_bios(self.console.bus.ours);
        self.restarted();
    }
    fn disc_in(&mut self, d: Option<Arc<Disc>>, restart: bool) {
        // (A program goes on, with a disc to read from; until it's the disc that's to be started.)
        if restart {
            if self.console.bus.program.take().is_some() {
                self.symbols.clear();
                self.source = None;
            }
            self.console.bus.cd.insert(d);
            self.cycled();
        } else {
            self.console.insert_disc(d);
            self.changed();
        }
    }
    fn on_card(&mut self, slot: usize, f: impl FnOnce(&mut [u8]) -> Result<(), String>) -> Answer {
        let mut d = self.card(slot).ok_or("There’s no backup memory in the cartridge slot.")?.to_vec();
        f(&mut d)?;
        let answer = inspect::card(&d);
        self.insert_card(slot, d);
        let b = &mut self.console.bus;
        *if slot == 0 { &mut b.backup_writes } else { &mut b.cart_writes } += 1;
        Ok(answer)
    }

    fn status(&self) -> Value {
        let c = &self.console;
        let b = &c.bus;
        let pc = c.cpu(self.debug.slave).pc;
        json!({
            "bios": c.bios_name(), "ownBIOS": !b.ours, "disc": c.disc().map(|d| inspect::disc(d)), "program": b.program.is_some(), "seconds": c.seconds(), "cycles": c.time(), "frame": b.frames, "cpu": CPUS[self.debug.slave as usize], "pc": pc,
            "place": self.symbols.describe(pc), "drive": b.cd.status(), "width": b.vdp2.width, "height": b.vdp2.height, "refresh": inspect::refresh_rate(c), "pal": b.vdp2.pal, "region": c.region.name(), "cartridge": b.cart_kind.name(),
            "slaveOn": c.slave_on, "soundOn": b.scsp.running, "crashed": c.master.crashes + c.slave.crashes > 0, "breakpoints": self.debug.breakpoints.len(), "symbols": self.symbols.len(),
            "canRewindSeconds": self.rewind.oldest().map_or(0.0, |o| debug::seconds(c.time().saturating_sub(o))),
        })
    }

    fn instruction(&self, at: u32) -> disasm::Instruction {
        disasm::disassemble(debug::read(&self.console, at, 2) as u16, at, &|a| self.symbols.label(a))
    }

    /// Where it's stopped, for the ends of steps.
    fn place(&self) -> Value {
        let c = &self.console;
        let pc = c.cpu(self.debug.slave).pc;
        let l = self.symbols.line(pc);
        json!({"cpu": CPUS[self.debug.slave as usize], "pc": pc, "place": self.symbols.describe(pc), "instruction": self.instruction(pc).text, "seconds": c.seconds(), "cycles": c.time(), "frame": c.bus.frames, "file": l.map(|l| l.0), "line": l.map(|l| l.1)})
    }

    /// A number, or an expression that makes one.
    fn number(&self, a: &Value, key: &str) -> Result<u32, String> {
        match &a[key] {
            Value::Number(n) => n.as_i64().map(|v| v as u32).ok_or(format!("“{key}” should be a whole number.")),
            Value::String(s) => Ok(expr::eval(s, &View { c: &self.console, slave: self.debug.slave, symbols: &self.symbols })? as u32),
            _ => Err(format!("It needs “{key}”.")),
        }
    }
    fn number_or(&self, a: &Value, key: &str, or: u32) -> Result<u32, String> {
        if a[key].is_null() { Ok(or) } else { self.number(a, key) }
    }

    /// Bytes as `hex`, `text`, or a `value` of a `size`.
    fn bytes(&self, a: &Value) -> Result<Vec<u8>, String> {
        if let Some(h) = a["hex"].as_str() {
            return unhex(h).ok_or("That isn’t hex bytes.".into());
        }
        if let Some(t) = a["text"].as_str() {
            return Ok(t.as_bytes().to_vec());
        }
        let v = self.number(a, "value").map_err(|_| "It needs “hex”, “text” or a “value”.")?;
        let n = self.number_or(a, "size", if v > 0xFFFF { 4 } else if v > 0xFF { 2 } else { 1 })?;
        if !(1..=4).contains(&n) {
            return Err("The size can be 1 to 4 bytes.".into());
        }
        Ok(v.to_be_bytes()[4 - n as usize..].to_vec())
    }

    /// Reads one of the machine's memories: they're not all where the processors can see them.
    fn peek_in(&self, space: &str, at: u32, out: &mut [u8]) -> Result<(), String> {
        let c = &self.console;
        let b = &c.bus;
        let at = at as usize;
        let from = |d: &[u8], out: &mut [u8]| out.iter_mut().enumerate().for_each(|(i, o)| *o = d.get(at + i).copied().unwrap_or(0));
        let words = |d: &[u16], out: &mut [u8]| out.iter_mut().enumerate().for_each(|(i, o)| *o = d.get((at + i) / 2).map_or(0, |w| w.to_be_bytes()[(at + i) & 1]));
        let longs = |d: &[u32], out: &mut [u8]| out.iter_mut().enumerate().for_each(|(i, o)| *o = d.get((at + i) / 4).map_or(0, |w| w.to_be_bytes()[(at + i) & 3]));
        match space {
            "cpu" => self.peek(at as u32, out),
            "low" => from(&b.low, out),
            "high" => from(&b.high, out),
            "vdp1" => words(&b.vdp1.vram, out),
            "framebuffer" => words(&b.vdp1.frames[b.vdp1.drawing], out),
            "shown" => words(&b.vdp1.frames[1 - b.vdp1.drawing], out),
            "vdp2" => words(&b.vdp2.vram, out),
            "cram" => words(&b.vdp2.cram, out),
            "sound" => words(&b.scsp.chip.ram, out),
            "backup" => from(&b.backup, out),
            "cartridge" => from(&b.cart, out),
            "bios" => from(&b.bios, out),
            "dsp" => longs(&b.dsp.program, out),
            "cache" => from(&c.cpu(self.debug.slave).cache.data[..], out),
            _ => return Err(format!("“{space}” isn’t one of its memories: they’re {}.", SPACES.join(", "))),
        }
        Ok(())
    }
    fn poke_in(&mut self, space: &str, at: u32, d: &[u8]) -> Result<(), String> {
        if space == "cpu" {
            return if self.write(at, d) { Ok(()) } else { Err("There’s no memory there.".into()) };
        }
        let slave = self.debug.slave;
        let c = &mut self.console;
        let at = at as usize;
        fn bytes(m: &mut [u8], at: usize, d: &[u8]) -> bool {
            m.get_mut(at..at + d.len()).map(|m| m.copy_from_slice(d)).is_some()
        }
        fn words(m: &mut [u16], at: usize, d: &[u8]) -> bool {
            let ok = (at + d.len()).div_ceil(2) <= m.len();
            if ok {
                for (i, v) in d.iter().enumerate().map(|(i, v)| (at + i, *v as u16)) {
                    m[i / 2] = if i & 1 == 0 { m[i / 2] & 0xFF | v << 8 } else { m[i / 2] & 0xFF00 | v };
                }
            }
            ok
        }
        let b = &mut c.bus;
        let ok = match space {
            "low" => bytes(&mut b.low, at, d),
            "high" => bytes(&mut b.high, at, d),
            "vdp1" => words(&mut b.vdp1.vram, at, d),
            "framebuffer" => words(&mut b.vdp1.frames[b.vdp1.drawing], at, d),
            "shown" => words(&mut b.vdp1.frames[1 - b.vdp1.drawing], at, d),
            "vdp2" => words(&mut b.vdp2.vram, at, d),
            "cram" => {
                let ok = at + d.len() <= 4096;
                (0..d.len()).filter(|_| ok).for_each(|i| b.poke(0x5F0_0000 + (at + i) as u32, d[i]));
                ok
            }
            "sound" => words(&mut b.scsp.chip.ram, at, d),
            "backup" => {
                b.backup_writes += 1;
                bytes(&mut b.backup, at, d)
            }
            "cartridge" => {
                b.cart_writes += 1;
                bytes(&mut b.cart, at, d)
            }
            "bios" => bytes(&mut b.bios, at, d),
            "cache" => bytes(&mut c.cpu_mut(slave).cache.data[..], at, d),
            "dsp" => return Err("The DSP’s program can only be written by loading it.".into()),
            _ => return Err(format!("“{space}” isn’t one of its memories: they’re {}.", SPACES.join(", "))),
        };
        if !ok {
            return Err("That’s past the end of it.".into());
        }
        // (What the processors have of it already's out of date.)
        self.forget(space, at as u32, d.len() as u32);
        self.changed();
        Ok(())
    }
    fn forget(&mut self, space: &str, at: u32, n: u32) {
        let base = match space { "low" => 0x20_0000, "high" => 0x600_0000, _ => return };
        for i in 0..n {
            let a = base + at + i;
            let v = self.console.bus.look(a).unwrap_or(0);
            self.console.master.poked(a, v);
            self.console.slave.poked(a, v);
        }
    }

    fn put(&mut self, at: u32, b: &[u8]) -> bool {
        b.iter().enumerate().all(|(i, v)| {
            let a = at.wrapping_add(i as u32);
            if a >> 29 >= 2 || !debug::is_memory(a) && self.console.bus.look(a & 0x7FF_FFFF).is_none() {
                return false;
            }
            self.console.bus.poke(a & 0x7FF_FFFF, *v);
            // (A processor may have its own copy.)
            self.console.master.poked(a & 0x7FF_FFFF, *v);
            self.console.slave.poked(a & 0x7FF_FFFF, *v);
            true
        })
    }
    pub fn write(&mut self, at: u32, b: &[u8]) -> bool {
        let ok = self.put(at, b);
        self.changed();
        ok
    }

    /// Looks through the console's memories.
    fn search(&self, a: &Value) -> Answer {
        let want = self.bytes(a)?;
        if want.is_empty() {
            return Err("What for?".into());
        }
        let max = self.number_or(a, "max", 100)? as usize;
        let c = &self.console;
        let mut found: Vec<u32> = Vec::new();
        if let Some(l) = a["within"].as_array() {
            // Narrowing down an earlier search.
            found.extend(l.iter().filter_map(|x| x.as_u64()).map(|x| x as u32).filter(|x| want.iter().enumerate().all(|(i, w)| debug::peek(c, x + i as u32) == Some(*w))));
        } else {
            let mut look = |d: &[u8], at: u32| {
                for i in 0..(d.len() + 1).saturating_sub(want.len()) {
                    if d[i] == want[0] && d[i..i + want.len()] == want[..] {
                        found.push(at + i as u32);
                    }
                }
            };
            let bytes = |d: &[u16]| d.iter().flat_map(|w| w.to_be_bytes()).collect::<Vec<u8>>();
            let b = &c.bus;
            look(&b.high, 0x0600_0000);
            look(&b.low, 0x0020_0000);
            look(&bytes(&b.scsp.chip.ram), 0x25A0_0000);
            look(&bytes(&b.vdp1.vram), 0x25C0_0000);
            look(&bytes(&b.vdp2.vram), 0x25E0_0000);
        }
        let total = found.len();
        found.truncate(max);
        Ok(json!({"addresses": found, "total": total}))
    }

    fn disassemble(&self, a: &Value) -> Answer {
        let c = &self.console;
        let count = self.number_or(a, "count", 32)?.min(4096);
        match a["cpu"].as_str() {
            Some("sound") => {
                let k = &c.bus.scsp.cpu;
                let word = |a: u32| c.bus.scsp.chip.ram.get((a & 0xF_FFFF) as usize / 2).copied().unwrap_or(0xFFFF);
                let mut at = self.number_or(a, "address", k.pc)? & 0xFF_FFFE;
                // (Its instructions are of any length: to go back, one starts well before and sees which lead to here.)
                let before = self.number_or(a, "before", 0)?.min(4096) as usize;
                if before > 0 {
                    for start in (0..12).map(|i| at.saturating_sub(before as u32 * 4 + 40 + i * 2)) {
                        let (mut x, mut way) = (start, vec![]);
                        while x < at {
                            way.push(x);
                            x += m68k::disasm::disassemble(x, &word, &|_| None).words.len() as u32 * 2;
                        }
                        if x == at {
                            at = way[way.len().saturating_sub(before)..].first().copied().unwrap_or(at);
                            break;
                        }
                    }
                }
                return Ok((0..count).map(|_| {
                    let i = m68k::disasm::disassemble(at, &word, &|_| None);
                    let v = json!({"address": at, "hex": i.words.iter().map(|w| format!("{w:04X}")).collect::<Vec<_>>().join(" "), "current": at == k.pc, "text": i.text, "target": i.target});
                    at = at.wrapping_add(i.words.len() as u32 * 2) & 0xFF_FFFF;
                    v
                }).collect());
            }
            Some("dsp") => {
                let d = &c.bus.dsp;
                let at = self.number_or(a, "address", d.pc as u32)?;
                return Ok((0..count.min(256)).map(|i| {
                    let at = (at + i & 255) as usize;
                    json!({"address": at, "hex": format!("{:08X}", d.program[at]), "current": at == d.pc as usize, "text": crate::dsp::disassemble(d.program[at])})
                }).collect());
            }
            _ => {}
        }
        let z = c.cpu(self.which(a)?);
        let pc = z.pc;
        let from = (self.number_or(a, "address", pc)? & !1).wrapping_sub(self.number_or(a, "before", 0)?.min(4096) * 2);
        let mut last = None;
        let mut out: Vec<Value> = vec![];
        for n in 0..count {
            let at = from.wrapping_add(n * 2);
            let mut i = self.instruction(at);
            if !debug::is_memory(at) {
                i.text = "—".into();
            } else if self.symbols.sort(at) == Some(asm::Sort::Data) && at != pc {
                i.text = format!(".word   0x{:04X}", i.word);
                (i.target, i.address) = (None, None);
            }
            let mut v = json!({"address": at, "hex": format!("{:04X}", i.word), "current": at == pc, "text": i.text, "slot": i.slot});
            if let Some(s) = self.symbols.exact(at) {
                v["symbol"] = json!(s);
            }
            if let Some(l) = self.symbols.line(at) {
                if last != Some(l) {
                    v["file"] = json!(l.0);
                    v["line"] = json!(l.1);
                }
                last = Some(l);
            }
            if let Some(t) = i.target {
                v["target"] = json!(t);
            }
            let here = names::fold(at);
            if let Some(b) = self.debug.breakpoints.iter().find(|b| b.kind == Kind::Execute && here.wrapping_sub(names::fold(b.address)) < b.length) {
                v["breakpoint"] = json!(b.id);
                v["breakpointEnabled"] = json!(b.enabled);
            }
            if let Some(p) = self.debug.profile.get(&at) {
                v["count"] = json!(p.1);
                v["cycles"] = json!(p.0);
            }
            if at == pc {
                // What's at the address the instruction about to run uses.
                if let Some((to, size, _)) = disasm::access(i.word, &z.r, z.gbr) {
                    v["note"] = json!(format!("{} = 0x{:0w$X}", self.symbols.name(to), debug::read(c, to, size), w = size as usize * 2));
                }
            }
            out.push(v);
        }
        Ok(json!(out))
    }

    /// Conditions are tried once, so mistakes show now and not later.
    fn check(&self, a: &Value) -> Result<(), String> {
        match a["condition"].as_str() {
            Some(s) if !s.is_empty() => {
                let r = expr::eval(s, &View { c: &self.console, slave: self.debug.slave, symbols: &self.symbols });
                r.map(|_| ()).or_else(|e| if e.contains("zero") { Ok(()) } else { Err(e) })
            }
            _ => Ok(()),
        }
    }

    fn add_breakpoint(&mut self, a: &Value) -> Answer {
        let k = a["kind"].as_str().unwrap_or("execute");
        let kind = KINDS.iter().find(|x| x.0 == k).map(|x| x.1).ok_or(format!("“{k}” isn’t a kind of breakpoint: {}.", KINDS.map(|k| k.0).join(", ")))?;
        self.check(a)?;
        let address = match kind {
            Kind::Crash => self.number_or(a, "address", 0)?.min(127),
            Kind::Interrupt => match a["source"].as_str() {
                Some(s) if !s.is_empty() => SOURCES.iter().find(|x| x.0.eq_ignore_ascii_case(s)).ok_or(format!("“{s}” isn’t an interrupt: they’re {}.", SOURCES.map(|s| s.0).join(", ")))?.1,
                _ => self.number_or(a, "address", 0)?.min(127),
            },
            _ => match (a["file"].as_str(), a["line"].as_u64()) {
                (Some(f), Some(l)) => self.symbols.line_address(f, l as u32).ok_or(format!("No code came from line {l} of {f}."))?.0,
                _ => self.number(a, "address")?,
            },
        };
        if kind == Kind::Execute && (address & 1 != 0 || !debug::is_memory(address)) {
            return Err(format!("No code can run at 0x{address:08X}."));
        }
        let length = self.number_or(a, "length", 1)?;
        let id = {
            let b = self.debug.add(kind, address, length);
            set(b, a);
            b.id
        };
        self.debug.refresh(&mut self.console.bus);
        let b = self.debug.breakpoints.iter().find(|b| b.id == id).unwrap();
        Ok(self.describe(b))
    }

    fn describe(&self, b: &Breakpoint) -> Value {
        let kind = KINDS.iter().find(|k| k.1 == b.kind).unwrap().0;
        let place = match b.kind {
            Kind::Interrupt if b.address == 0 => "any interrupt".into(),
            Kind::Interrupt => debug::vector(b.address as u8, false),
            Kind::Crash if b.address == 0 => "anything that’s gone wrong".into(),
            Kind::Crash => debug::vector(b.address as u8, false),
            Kind::Scanline => format!("line {} of the picture", b.address),
            _ => self.symbols.name(b.address),
        };
        let l = if b.kind == Kind::Execute { self.symbols.line(b.address) } else { None };
        json!({
            "id": b.id, "kind": kind, "address": b.address, "length": b.length, "place": place, "condition": b.condition, "log": b.log, "ignore": b.ignore,
            "hits": b.hits, "enabled": b.enabled, "cpu": b.cpu.map(|s| CPUS[s as usize]), "file": l.map(|l| l.0), "line": l.map(|l| l.1),
        })
    }

    /// Sets what to run to. The machine then has to be run: it stops when it's there.
    fn step(&mut self, a: &Value) -> Answer {
        self.debug.slave = self.which(a)?;
        let slave = self.debug.slave;
        let c = &self.console;
        let z = c.cpu(slave);
        if slave && !c.slave_on {
            return Err("The second processor’s off.".into());
        }
        let (pc, sp) = (z.pc, z.r[15]);
        let n = self.number_or(a, "count", 1)?.max(1) as u64;
        let line = self.symbols.line(pc).map(|(f, l)| (f.to_string(), l));
        let i = self.instruction(pc);
        let goal = match a["kind"].as_str().unwrap_or("into") {
            "into" => Goal::Instructions(n),
            // (After what's in its delay slot, that is; a TRAPA hasn't one.)
            "over" if i.is_call => Goal::At { pc: pc.wrapping_add(if i.slot { 4 } else { 2 }), sp },
            "over" => Goal::Instructions(1),
            "out" => {
                let stack = debug::call_stack(c, slave);
                let f = stack.get(1).ok_or("It’s not clear where this returns to.")?;
                Goal::At { pc: f.pc.wrapping_add(4), sp: f.sp }
            }
            "frame" => Goal::Frame(c.bus.frames + n),
            "scanline" => {
                let line = match a["line"].as_u64() {
                    Some(l) => l as usize,
                    None => c.bus.y + n as usize,
                };
                Goal::Scanline(line % c.bus.total, c.bus.line_at)
            }
            "interrupt" => Goal::Interrupt(z.interrupts),
            "to" => Goal::At { pc: self.number(a, "address")?, sp: 0 },
            k @ ("line" | "line_over") => match line {
                Some((file, line)) => Goal::Line { file, line, over: k == "line_over", away: None },
                None => return self.step(&json!({"kind": if k == "line" { "into" } else { "over" }})),
            },
            k => return Err(format!("“{k}” isn’t a kind of step.")),
        };
        self.debug.goal = Some(goal);
        self.debug.pass = Some(self.console.moment());
        Ok(Value::Null)
    }

    fn trace(&mut self, a: &Value) -> Answer {
        if let Some(on) = a["on"].as_bool() {
            if on && !self.debug.trace_on {
                self.debug.trace.clear();
            }
            self.debug.trace_on = on;
        }
        let n = self.number_or(a, "count", 100)? as usize;
        let d = &self.debug;
        let lines: Vec<Value> = d.trace.iter().skip(d.trace.len().saturating_sub(n)).map(|t| {
            let i = disasm::disassemble(t.op, t.pc, &|a| self.symbols.label(a));
            let r = format!("{}  PR {:08X}  SR {:03X}", t.r.iter().map(|v| format!("{v:08X}")).collect::<Vec<_>>().join(" "), t.pr, t.sr);
            json!({"address": t.pc, "hex": format!("{:04X}", t.op), "cycle": t.at, "cpu": CPUS[t.slave as usize], "text": i.text, "place": self.symbols.describe(t.pc), "registers": r})
        }).collect();
        Ok(json!({"on": d.trace_on, "lines": lines, "kept": d.trace.len()}))
    }

    fn profile(&mut self, a: &Value) -> Answer {
        if flag(a, "clear") {
            self.debug.profile.clear();
        }
        if let Some(on) = a["on"].as_bool() {
            self.debug.profile_on = on;
        }
        let d = &self.debug;
        let total: u64 = d.profile.values().map(|p| p.0).sum();
        let max = self.number_or(a, "max", 40)? as usize;
        // By routine: each symbol's, or without symbols, each 256 bytes.
        let mut by: BTreeMap<u32, (u64, u64, String)> = BTreeMap::new();
        for (&at, &(n, count)) in &d.profile {
            let (key, name) = match self.symbols.at(at) {
                Some((s, _, off)) => (at.wrapping_sub(off), s.to_string()),
                None => (at & !0xFF, format!("0x{:08X}", at & !0xFF)),
            };
            let e = by.entry(key).or_insert((0, 0, name));
            e.0 += n;
            e.1 += count as u64;
        }
        let mut v: Vec<_> = by.into_iter().collect();
        v.sort_by_key(|x| std::cmp::Reverse(x.1 .0));
        let functions: Vec<Value> = v.iter().take(max).map(|(at, (n, count, name))| json!({
            "address": at, "name": name, "cycles": n, "instructions": count, "percent": *n as f64 * 100.0 / total.max(1) as f64,
        })).collect();
        Ok(json!({"on": d.profile_on, "cycles": total, "functions": functions}))
    }
}

pub const SPACES: [&str; 14] = ["cpu", "low", "high", "vdp1", "framebuffer", "shown", "vdp2", "cram", "sound", "backup", "cartridge", "bios", "dsp", "cache"];

fn slot(a: &Value) -> usize {
    a["slot"].as_u64().unwrap_or(1).clamp(1, 2) as usize - 1
}

/// Commands that don't need a machine.
pub fn lone_command(name: &str, a: &Value) -> Answer {
    let open = || Disc::open(Path::new(text(a, "path")?));
    let read = || std::fs::read(text(a, "path")?).map_err(|e| e.to_string());
    let on_card = |f: &dyn Fn(&mut Vec<u8>) -> Result<(), String>| {
        let mut d = read()?;
        f(&mut d)?;
        std::fs::write(text(a, "path")?, &d).map_err(|e| e.to_string())?;
        Ok(inspect::card(&d))
    };
    match name {
        "disc" => Ok(inspect::disc(&open()?)),
        "disc_files" => files(&open()?, a["directory"].as_str().unwrap_or("")),
        "extract" => {
            let d = open()?;
            let f = d.find(text(a, "file")?).ok_or("That file isn’t on the disc.")?;
            std::fs::write(text(a, "to")?, d.file(&f)).map_err(|e| e.to_string())?;
            Ok(json!({"size": f.size}))
        }
        // A program's source, made into the bytes that would go on a disc; or into a disc.
        "build" => {
            let made = asm::assemble_file(Path::new(text(a, "path")?), &expr::Nothing)?;
            let (b, to) = (made.bytes()?, text(a, "to")?);
            if to.to_lowercase().ends_with(".iso") {
                let title = Path::new(text(a, "path")?).file_stem().map_or(String::new(), |n| n.to_string_lossy().into_owned());
                std::fs::write(to, disc::bootable(&title, &b, made.at, made.start()))
            } else { std::fs::write(to, &b) }.map_err(|e| e.to_string())?;
            Ok(json!({"size": b.len(), "start": made.start(), "address": made.at, "labels": made.labels.len()}))
        }
        "bios" => {
            let b = read()?;
            Ok(json!({"valid": bios::valid(&b), "name": bios::name(&b)}))
        }
        "card" => Ok(inspect::card(&read()?)),
        "delete_save" => on_card(&|d| if backup::delete(d, text(a, "name")?) { Ok(()) } else { Err("There’s no save called that.".into()) }),
        "import_save" => on_card(&|d| backup::import(d, &std::fs::read(text(a, "from")?).map_err(|e| e.to_string())?).map(|_| ())),
        "export_save" => {
            let d = backup::export(&read()?, text(a, "name")?).ok_or("There’s no save called that.")?;
            std::fs::write(text(a, "to")?, &d).map_err(|e| e.to_string())?;
            Ok(json!({"size": d.len()}))
        }
        "new_card" => {
            let mut d = vec![0; if slot(a) == 1 { CartKind::Backup.size() } else { BACKUP }];
            backup::format(&mut d);
            std::fs::write(text(a, "path")?, d).map_err(|e| e.to_string())?;
            Ok(Value::Null)
        }
        // What a file's to be opened as.
        "kind" => Ok(json!(kind(Path::new(text(a, "path")?)))),
        "buttons" => Ok(json!(BUTTONS.iter().filter(|b| !b.is_empty()).collect::<Vec<_>>())),
        _ => Err(format!("There’s no “{name}” command, without a console.")),
    }
}

fn files(d: &Disc, path: &str) -> Answer {
    let dir = if path.trim_matches(['/', '\\']).is_empty() { d.root() } else { d.find(path) }.ok_or("There’s no such folder on the disc.")?;
    if !dir.directory {
        return Err("That’s a file, not a folder.".into());
    }
    let one = |e: &Entry| json!({"name": e.name, "size": e.size, "sector": e.lba, "folder": e.directory});
    Ok(d.list(&dir).iter().map(one).collect())
}

fn set(b: &mut Breakpoint, a: &Value) {
    if let Some(s) = a["condition"].as_str() {
        b.condition = s.trim().into();
    }
    if let Some(s) = a["log"].as_str() {
        b.log = s.into();
    }
    if let Some(n) = a["ignore"].as_u64() {
        b.ignore = n as u32;
    }
    if let Some(v) = a["enabled"].as_bool() {
        b.enabled = v;
    }
    if let Some(s) = a["cpu"].as_str() {
        b.cpu = CPUS.iter().position(|c| *c == s).map(|i| i == 1);
    }
    if let Some(v) = a["hits"].as_u64() {
        b.hits = v as u32;
    }
}

fn reason(r: &Reason) -> Value {
    json!({"kind": r.kind, "text": r.text, "breakpoint": r.breakpoint})
}
fn text<'a>(a: &'a Value, key: &str) -> Result<&'a str, String> {
    a[key].as_str().ok_or(format!("It needs “{key}”."))
}
fn flag(a: &Value, key: &str) -> bool {
    a[key].as_bool().unwrap_or(false)
}
pub fn hex(b: &[u8]) -> String {
    b.iter().map(|b| format!("{b:02X}")).collect()
}
pub fn unhex(s: &str) -> Option<Vec<u8>> {
    let d: Vec<u8> = s.chars().filter(|c| !c.is_whitespace()).map(|c| c.to_digit(16).map(|d| d as u8)).collect::<Option<_>>()?;
    (d.len() % 2 == 0).then(|| d.chunks(2).map(|p| p[0] << 4 | p[1]).collect())
}
