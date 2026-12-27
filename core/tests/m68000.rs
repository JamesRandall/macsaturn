//! The 68000 against SingleStepTests' cases, if they're to hand: SST_68000 is
//! the `v1` folder of github.com/SingleStepTests/m68000. Every register, every
//! byte, every bus access in order, and how long it all took.

use saturn_core::m68k::{Bus, Cpu};
use std::collections::HashMap;

#[derive(Default)]
struct Flat {
    ram: HashMap<u32, u8>,
    clocks: u32,
    log: Vec<(char, u32, u32, char)>,
}
impl Flat {
    fn get(&self, a: u32) -> u8 {
        self.ram.get(&(a & 0xFF_FFFF)).copied().unwrap_or(0)
    }
}
impl Bus for Flat {
    fn read8(&mut self, a: u32) -> u8 {
        self.clocks += 4;
        let v = self.get(a);
        self.log.push(('r', a & 0xFF_FFFF, v as u32, 'b'));
        v
    }
    fn read16(&mut self, a: u32) -> u16 {
        self.clocks += 4;
        let v = (self.get(a) as u16) << 8 | self.get(a + 1) as u16;
        self.log.push(('r', a & 0xFF_FFFF, v as u32, 'w'));
        v
    }
    fn write8(&mut self, a: u32, v: u8) {
        self.clocks += 4;
        self.ram.insert(a & 0xFF_FFFF, v);
        self.log.push(('w', a & 0xFF_FFFF, v as u32, 'b'));
    }
    fn write16(&mut self, a: u32, v: u16) {
        self.clocks += 4;
        self.ram.insert(a & 0xFF_FFFF, (v >> 8) as u8);
        self.ram.insert(a.wrapping_add(1) & 0xFF_FFFF, v as u8);
        self.log.push(('w', a & 0xFF_FFFF, v as u32, 'w'));
    }
    fn fetch(&mut self, a: u32, _: bool) -> u16 {
        self.read16(a)
    }
    fn idle(&mut self, clocks: u32) {
        self.clocks += clocks;
    }
    fn ipl(&self) -> u8 {
        0
    }
}

/// The suite's own binary format.
struct Reader<'a>(&'a [u8]);
impl Reader<'_> {
    fn u8(&mut self) -> u8 {
        let v = self.0[0];
        self.0 = &self.0[1..];
        v
    }
    fn u16(&mut self) -> u16 {
        u16::from_le_bytes([self.u8(), self.u8()])
    }
    fn u32(&mut self) -> u32 {
        self.u16() as u32 | (self.u16() as u32) << 16
    }
    fn header(&mut self, magic: u32) {
        self.u32();
        assert_eq!(self.u32(), magic);
    }
    fn state(&mut self) -> Machine {
        self.header(0x0123_4567);
        let r = std::array::from_fn(|_| self.u32());
        let ahead = [self.u32() as u16, self.u32() as u16];
        let n = self.u32();
        Machine { r, ahead, ram: (0..n).map(|_| (self.u32(), self.u16())).collect() }
    }
}
/// D0-7, A0-6, USP, SSP, SR and PC.
struct Machine {
    r: [u32; 19],
    ahead: [u16; 2],
    ram: Vec<(u32, u16)>,
}
const NAMES: [&str; 19] = ["d0", "d1", "d2", "d3", "d4", "d5", "d6", "d7", "a0", "a1", "a2", "a3", "a4", "a5", "a6", "usp", "ssp", "sr", "pc"];

#[test]
fn single_steps() {
    let Ok(dir) = std::env::var("SST_68000") else {
        eprintln!("SST_68000 isn't set: skipped");
        return;
    };
    let only = std::env::var("ONLY").unwrap_or_default();
    let mut files: Vec<_> = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()).filter(|p| p.extension().is_some_and(|e| e == "bin")).filter(|p| p.to_string_lossy().contains(&only)).collect();
    files.sort();
    let next = std::sync::atomic::AtomicUsize::new(0);
    let out = std::sync::Mutex::new(vec![]);
    std::thread::scope(|s| {
        for _ in 0..5 {
            s.spawn(|| {
                while let Some(p) = files.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
                    let r = file(p);
                    out.lock().unwrap().push((p.file_name().unwrap().to_string_lossy().to_string(), r));
                }
            });
        }
    });
    let mut out = out.into_inner().unwrap();
    out.sort_by(|a, b| a.0.cmp(&b.0));
    let (mut cases, mut wrong) = (0, 0);
    for (name, (total, state, bus, time, example)) in &out {
        cases += total;
        wrong += state + bus + time;
        if state + bus + time > 0 {
            println!("{name}: of {total}, state {state}, bus {bus}, time {time}\n{example}");
        }
    }
    println!("{} files, {cases} cases, {wrong} wrong", out.len());
    assert!(cases > 0, "There were no tests in SST_68000.");
    assert_eq!(wrong, 0);
}

type Report = (usize, usize, usize, usize, String);
fn file(p: &std::path::Path) -> Report {
    let data = std::fs::read(p).unwrap();
    let mut data = Reader(&data);
    assert_eq!(data.u32(), 0x1A3F_5D71);
    let total = data.u32() as usize;
    let (mut state, mut bus, mut time) = (0, 0, 0);
    let mut example = String::new();
    for _ in 0..total {
        data.header(0xABC1_2367);
        data.header(0x89AB_CDEF);
        let n = data.u32();
        let name: String = (0..n).map(|_| data.u8() as char).collect();
        let (i, f) = (data.state(), data.state());
        data.header(0x4567_89AB);
        let clocks = data.u32();
        let n = data.u32();
        let mut want = vec![];
        for _ in 0..n {
            let kind = data.u8();
            data.u32();
            if kind == 0 {
                continue;
            }
            let (_, a, v, high, low) = (data.u32(), data.u32(), data.u32(), data.u32(), data.u32());
            let (v, size) = match (high != 0, low != 0) {
                (true, true) => (v & 0xFFFF, 'w'),
                (true, false) => (v >> 8 & 0xFF, 'b'),
                _ => (v & 0xFF, 'b'),
            };
            let a = a & !1 | (high == 0) as u32;
            match kind {
                1 => want.push(('w', a, v, size)),
                2 => want.push(('r', a, v, size)),
                // TAS reads and writes in one go, and only what's read is given.
                3 => want.extend([('r', a, v, size), ('w', a, v | 0x80, size)]),
                // An address error: the bus never sees it.
                _ => {}
            }
        }
        let mut b = Flat::default();
        for (a, v) in &i.ram {
            b.ram.insert(*a, (v >> 8) as u8);
            b.ram.insert(a | 1, *v as u8);
        }
        let mut c = Cpu::new();
        c.set_sr(i.r[17] as u16);
        c.d.copy_from_slice(&i.r[..8]);
        c.a[..7].copy_from_slice(&i.r[8..15]);
        c.set_stack(false, i.r[15]);
        c.set_stack(true, i.r[16]);
        c.pc = i.r[18].wrapping_sub(4);
        [c.ir, c.irc] = i.ahead;
        c.step(&mut b);
        if name.contains("STOP") {
            // It's stopped where it is, with nothing more read ahead.
            c.pc = c.pc.wrapping_sub(4 * c.stopped as u32);
        }
        let mut bad = vec![];
        let (usp, ssp) = c.stacks();
        let got = [c.d[0], c.d[1], c.d[2], c.d[3], c.d[4], c.d[5], c.d[6], c.d[7], c.a[0], c.a[1], c.a[2], c.a[3], c.a[4], c.a[5], c.a[6], usp, ssp, c.sr() as u32, c.pc.wrapping_add(4)];
        for k in 0..19 {
            if got[k] != f.r[k] {
                bad.push(format!("{} {:X} not {:X}", NAMES[k], got[k], f.r[k]));
            }
        }
        if [c.ir, c.irc] != f.ahead {
            bad.push(format!("ahead {:X} {:X} not {:X?}", c.ir, c.irc, f.ahead));
        }
        for (a, v) in &f.ram {
            let g = (b.get(*a) as u16) << 8 | b.get(a | 1) as u16;
            if g != *v {
                bad.push(format!("[{a:X}] {g:X} not {v:X}"));
            }
        }
        let what = if !bad.is_empty() {
            state += 1;
            "state"
        } else if want != b.log {
            bus += 1;
            "bus"
        } else if b.clocks != clocks {
            time += 1;
            "time"
        } else {
            continue;
        };
        if example.lines().count() < 3 {
            example += &format!("  {what} {name}: {} | {} clocks not {clocks}\n", bad.join(", "), b.clocks);
            if what == "bus" || !bad.is_empty() {
                example += &format!("    from {:X?} {:X?}\n    got  {:X?}\n    want {:X?}\n", i.r, i.ahead, b.log, want);
            }
        }
    }
    (total, state, bus, time, example)
}
