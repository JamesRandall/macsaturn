//! The DSP in the SCU, which does sums for 3D: four small memories, a
//! multiplier and an adder that all work at once, in 32-bit instructions
//! that say what each of them's to do.

use crate::state::{State, Sync};

#[derive(Default)]
pub struct Dsp {
    pub program: Vec<u32>,
    pub data: Vec<u32>,
    pub pc: u8,
    pub ct: [u8; 4],
    pub rx: i32,
    pub ry: i32,
    /// 48 bits each, with their sign carried on to the top.
    pub p: i64,
    pub a: i64,
    alu: i64,
    pub lop: u16,
    pub top: u8,
    pub ra0: u32,
    pub wa0: u32,
    pub s: bool,
    pub z: bool,
    pub c: bool,
    pub v: bool,
    pub ended: bool,
    pub running: bool,
    pub paused: bool,
    /// The instruction after a jump's been fetched already, and runs first.
    slot: Option<u8>,
    /// How many more times the next one's to go.
    again: bool,
    /// How many steps a DMA still has to go: T0.
    pub busy: u32,
    waiting: bool,
    pub port: u8,
    pub steps: u64,
}
impl Sync for Dsp {
    fn sync(&mut self, s: &mut State) {
        self.program.resize(256, 0);
        self.data.resize(256, 0);
        self.program.iter_mut().for_each(|v| v.sync(s));
        self.data.iter_mut().for_each(|v| v.sync(s));
        self.pc.sync(s);
        self.ct.sync(s);
        self.rx.sync(s);
        self.ry.sync(s);
        self.p.sync(s);
        self.a.sync(s);
        self.alu.sync(s);
        self.lop.sync(s);
        self.top.sync(s);
        self.ra0.sync(s);
        self.wa0.sync(s);
        for f in [&mut self.s, &mut self.z, &mut self.c, &mut self.v, &mut self.ended, &mut self.running, &mut self.paused, &mut self.again, &mut self.waiting] {
            f.sync(s);
        }
        self.slot.sync(s);
        self.busy.sync(s);
        self.port.sync(s);
        self.steps.sync(s);
    }
}
/// Something it wants moved, which only what's outside can do.
pub struct Move {
    /// Into the DSP, from the address; or the other way.
    pub inward: bool,
    /// Which of its memories: 4 is the program.
    pub bank: u8,
    pub address: u32,
    pub count: u32,
    /// The step, as the instruction has it: 0 to 7.
    pub add: u8,
    hold: bool,
}
pub enum Stop {
    /// It's done as much as it was asked to, or isn't running.
    Done,
    Move(Move),
    /// It's ended, and wants to interrupt.
    Interrupt,
}

fn wide(v: i64) -> i64 {
    v << 16 >> 16
}

impl Dsp {
    pub fn new() -> Dsp {
        Dsp { program: vec![0; 256], data: vec![0; 256], ..Default::default() }
    }
    pub fn control(&mut self) -> u32 {
        let v = self.look();
        (self.v, self.ended) = (false, false);
        v
    }
    pub fn look(&self) -> u32 {
        ((self.busy > 0) as u32) << 23 | (self.s as u32) << 22 | (self.z as u32) << 21 | (self.c as u32) << 20 | (self.v as u32) << 19 | (self.ended as u32) << 18 | (self.running as u32) << 16 | self.pc as u32
    }
    /// True if it's to do one step.
    pub fn set_control(&mut self, v: u32) -> bool {
        if v & 1 << 25 != 0 {
            self.paused = true;
        }
        if v & 1 << 26 != 0 {
            self.paused = false;
        }
        if v & 1 << 15 != 0 {
            self.pc = v as u8;
            self.slot = None;
            self.again = false;
        }
        self.running = v & 1 << 16 != 0;
        !self.running && v & 1 << 17 != 0
    }
    pub fn load_program(&mut self, v: u32) {
        self.program[self.pc as usize] = v;
        self.pc = self.pc.wrapping_add(1);
    }
    pub fn data_port(&mut self, v: Option<u32>) -> u32 {
        let i = self.port as usize;
        self.port = self.port.wrapping_add(1);
        let was = self.data[i];
        if let Some(v) = v {
            self.data[i] = v;
        }
        was
    }

    fn condition(&self, op: u32) -> bool {
        let v = op >> 19 & 1 != 0 && self.z || op >> 20 & 1 != 0 && self.s || op >> 21 & 1 != 0 && self.c || op >> 22 & 1 != 0 && self.busy > 0;
        v == (op >> 24 & 1 != 0)
    }
    /// A word from one of its memories, and which one's counter that moves on.
    fn source(&self, k: u32, moves: &mut u8) -> u32 {
        let b = (k & 3) as usize;
        if k & 4 != 0 {
            *moves |= 1 << b;
        }
        self.data[b << 6 | (self.ct[b] & 63) as usize]
    }
    fn put(&mut self, k: u32, v: u32, moves: &mut u8) {
        match k {
            0..=3 => {
                let b = k as usize;
                self.data[b << 6 | (self.ct[b] & 63) as usize] = v;
                *moves |= 1 << b;
            }
            4 => self.rx = v as i32,
            5 => self.p = v as i32 as i64,
            6 => self.ra0 = v & 0x1FF_FFFF,
            7 => self.wa0 = v & 0x1FF_FFFF,
            10 => self.lop = v as u16 & 0xFFF,
            11 => self.top = v as u8,
            12..=15 => self.ct[k as usize & 3] = v as u8 & 63,
            _ => {}
        }
    }

    /// Runs up to so many instructions, taking them off as it goes.
    pub fn run(&mut self, budget: &mut u32) -> Stop {
        while *budget > 0 && self.running && !self.paused {
            *budget -= 1;
            if let Some(s) = self.step() {
                return s;
            }
        }
        *budget = 0;
        Stop::Done
    }

    /// One instruction.
    pub fn step(&mut self) -> Option<Stop> {
        self.busy = self.busy.saturating_sub(1);
        let at = self.slot.take().unwrap_or_else(|| {
            let at = self.pc;
            self.pc = at.wrapping_add(1);
            at
        });
        let op = self.program[at as usize];
        if op >> 28 == 0xC && self.busy > 0 {
            // (One DMA at a time: it waits for the last.)
            self.slot = Some(at);
            return None;
        }
        self.steps += 1;
        if self.again {
            // This one's to go round again, until the count's run out.
            if self.lop > 0 {
                self.lop -= 1;
                self.slot = Some(at);
            } else {
                self.again = false;
            }
        }
        match op >> 30 {
            0 => self.operate(op),
            2 => {
                if op & 1 << 25 == 0 || self.condition(op) {
                    let v = if op & 1 << 25 == 0 { (op << 7) as i32 >> 7 } else { (op << 13) as i32 >> 13 } as u32;
                    match op >> 26 & 15 {
                        12 => {
                            self.top = self.pc;
                            self.jump(v as u8);
                        }
                        k => {
                            let mut moves = 0;
                            self.put(k, v, &mut moves);
                            self.advance(moves);
                        }
                    }
                }
            }
            3 => return self.special(op),
            _ => {}
        }
        None
    }
    fn jump(&mut self, to: u8) {
        self.slot = Some(self.pc);
        self.pc = to;
    }
    fn advance(&mut self, moves: u8) {
        for b in 0..4 {
            self.ct[b] = (self.ct[b] + (moves >> b & 1)) & 63;
        }
    }

    fn operate(&mut self, op: u32) {
        let (al, pl) = (self.a as u32, self.p as u32);
        let mut flags = |v: u32, c: bool| (self.z, self.s, self.c) = (v == 0, v >> 31 != 0, c);
        let high = self.a & !0xFFFF_FFFF;
        let low = |v: u32| high | v as i64;
        self.alu = match op >> 26 & 15 {
            1 => { let v = al & pl; flags(v, false); low(v) }
            2 => { let v = al | pl; flags(v, false); low(v) }
            3 => { let v = al ^ pl; flags(v, false); low(v) }
            4 => {
                let (v, c) = al.overflowing_add(pl);
                flags(v, c);
                self.v |= (al as i32).overflowing_add(pl as i32).1;
                low(v)
            }
            5 => {
                let (v, c) = al.overflowing_sub(pl);
                flags(v, c);
                self.v |= (al as i32).overflowing_sub(pl as i32).1;
                low(v)
            }
            6 => {
                let sum = self.a + self.p;
                let v = wide(sum);
                self.v |= v != sum;
                self.c = ((self.a as u64 & 0xFFFF_FFFF_FFFF) + (self.p as u64 & 0xFFFF_FFFF_FFFF)) >> 48 != 0;
                (self.z, self.s) = (v == 0, v < 0);
                v
            }
            8 => { let v = (al as i32 >> 1) as u32; flags(v, al & 1 != 0); low(v) }
            9 => { let v = al.rotate_right(1); flags(v, al & 1 != 0); low(v) }
            10 => { let v = al << 1; flags(v, al >> 31 != 0); low(v) }
            11 => { let v = al.rotate_left(1); flags(v, al >> 31 != 0); low(v) }
            15 => { let v = al.rotate_left(8); flags(v, al >> 24 & 1 != 0); low(v) }
            _ => self.a,
        };
        // Everything else happens at once, with what there was before.
        let product = wide((self.rx as i64).wrapping_mul(self.ry as i64));
        let mut moves = 0;
        let x = op >> 20 & 7;
        let y = op >> 14 & 7;
        let xv = if op & 1 << 25 != 0 || op >> 23 & 3 == 3 { self.source(x, &mut moves) } else { 0 };
        let yv = if op & 1 << 19 != 0 || op >> 17 & 3 == 3 { self.source(y, &mut moves) } else { 0 };
        let d = match op >> 12 & 3 {
            1 => Some(op as u8 as i8 as u32),
            3 => Some(match op & 15 { k @ 0..=7 => self.source(k, &mut moves), 9 => self.alu as u32, 10 => (self.alu >> 16) as u32, _ => u32::MAX }),
            _ => None,
        };
        if op & 1 << 25 != 0 {
            self.rx = xv as i32;
        }
        match op >> 23 & 3 {
            2 => self.p = product,
            3 => self.p = xv as i32 as i64,
            _ => {}
        }
        if op & 1 << 19 != 0 {
            self.ry = yv as i32;
        }
        match op >> 17 & 3 {
            1 => self.a = 0,
            2 => self.a = self.alu,
            3 => self.a = yv as i32 as i64,
            _ => {}
        }
        if let Some(v) = d {
            let k = op >> 8 & 15;
            let mut also = 0;
            self.put(k, v, &mut also);
            // (Setting a counter wins over its moving on.)
            if k >= 12 {
                moves &= !(1 << (k & 3));
            }
            moves |= also;
        }
        self.advance(moves);
    }

    fn special(&mut self, op: u32) -> Option<Stop> {
        match op >> 27 & 7 {
            0 | 1 => {
                let mut moves = 0;
                let count = if op & 1 << 13 != 0 { self.source(op & 7, &mut moves) & 0xFF } else { op & 0xFF };
                self.advance(moves);
                let inward = op & 1 << 12 == 0;
                let count = if count == 0 { 256 } else { count };
                self.busy = count + 1;
                Some(Stop::Move(Move { inward, bank: (op >> 8 & 7).min(4) as u8, address: (if inward { self.ra0 } else { self.wa0 }) << 2, count, add: (op >> 15 & 7) as u8, hold: op & 1 << 14 != 0 }))
            }
            2 | 3 => {
                if op & 1 << 25 == 0 || self.condition(op) {
                    self.jump(op as u8);
                }
                None
            }
            4 => {
                if self.lop > 0 {
                    self.lop -= 1;
                    self.jump(self.top);
                }
                None
            }
            5 => {
                self.again = true;
                None
            }
            k => {
                self.running = false;
                self.ended = true;
                (k == 7).then_some(Stop::Interrupt)
            }
        }
    }

    /// One more word of a move, into the DSP.
    pub fn take(&mut self, m: &Move, i: u32, v: u32) {
        if m.bank == 4 {
            self.program[i as usize & 255] = v;
            return;
        }
        let b = m.bank as usize;
        self.data[b << 6 | (self.ct[b] & 63) as usize] = v;
        self.ct[b] = (self.ct[b] + 1) & 63;
    }
    pub fn give(&mut self, m: &Move) -> u32 {
        let b = (m.bank & 3) as usize;
        let v = self.data[b << 6 | (self.ct[b] & 63) as usize];
        self.ct[b] = (self.ct[b] + 1) & 63;
        v
    }
    /// The move's done, having got as far as `address`.
    pub fn moved(&mut self, m: &Move, address: u32) {
        if !m.hold {
            if m.inward { self.ra0 = address >> 2 } else { self.wa0 = address >> 2 }
        }
    }
}

/// One instruction, in the way Sega's assembler has them.
pub fn disassemble(op: u32) -> String {
    let source = |k: u32| format!("{}{}", if k & 4 != 0 { "MC" } else { "M" }, k & 3);
    let dest = |k: u32| ["MC0", "MC1", "MC2", "MC3", "RX", "PL", "RA0", "WA0", "?8", "?9", "LOP", "TOP", "CT0", "CT1", "CT2", "CT3"][k as usize & 15];
    let condition = |op: u32| {
        let name = match op >> 19 & 15 { 1 => "Z", 2 => "S", 3 => "ZS", 4 => "C", 8 => "T0", _ => "?" };
        format!("{}{name}", if op >> 24 & 1 != 0 { "" } else { "N" })
    };
    match op >> 30 {
        0 => {
            let mut out: Vec<String> = vec![];
            let alu = ["", "AND", "OR", "XOR", "ADD", "SUB", "AD2", "", "SR", "RR", "SL", "RL", "", "", "", "RL8"][(op >> 26 & 15) as usize];
            out.push(alu.into());
            if op >> 25 & 1 != 0 { out.push(format!("MOV {},X", source(op >> 20 & 7))) }
            match op >> 23 & 3 { 2 => out.push("MOV MUL,P".into()), 3 => out.push(format!("MOV {},P", source(op >> 20 & 7))), _ => {} }
            if op >> 19 & 1 != 0 { out.push(format!("MOV {},Y", source(op >> 14 & 7))) }
            match op >> 17 & 3 { 1 => out.push("CLR A".into()), 2 => out.push("MOV ALU,A".into()), 3 => out.push(format!("MOV {},A", source(op >> 14 & 7))), _ => {} }
            match op >> 12 & 3 {
                1 => out.push(format!("MOV #{},{}", op as u8 as i8, dest(op >> 8 & 15))),
                3 => out.push(format!("MOV {},{}", match op & 15 { k @ 0..=7 => source(k), 9 => "ALL".into(), 10 => "ALH".into(), _ => "?".into() }, dest(op >> 8 & 15))),
                _ => {}
            }
            let t = out.into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("  ");
            if t.is_empty() { "NOP".into() } else { t }
        }
        2 => {
            let to = if op >> 26 & 15 == 12 { "PC" } else { dest(op >> 26 & 15) };
            if op & 1 << 25 == 0 { format!("MVI #{},{to}", (op << 7) as i32 >> 7) } else { format!("MVI #{},{to},{}", (op << 13) as i32 >> 13, condition(op)) }
        }
        3 => match op >> 27 & 7 {
            0 | 1 => {
                let count = if op & 1 << 13 != 0 { source(op & 7) } else { format!("#{}", op & 255) };
                let bank = if op >> 8 & 7 >= 4 { "PRG".into() } else { format!("M{}", op >> 8 & 3) };
                let name = format!("DMA{}{}", if op & 1 << 14 != 0 { "H" } else { "" }, [0, 1, 2, 4, 8, 16, 32, 64][(op >> 15 & 7) as usize]);
                if op & 1 << 12 == 0 { format!("{name} D0,{bank},{count}") } else { format!("{name} {bank},D0,{count}") }
            }
            2 | 3 => if op & 1 << 25 == 0 { format!("JMP ${:02X}", op & 255) } else { format!("JMP {},${:02X}", condition(op), op & 255) },
            4 => "BTM".into(),
            5 => "LPS".into(),
            6 => "END".into(),
            _ => "ENDI".into(),
        },
        _ => format!("DC ${op:08X}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs a program to its end, with nowhere to move things to or from.
    fn run(program: &[u32]) -> Dsp {
        let mut d = Dsp::new();
        d.program[..program.len()].copy_from_slice(program);
        d.set_control(1 << 16 | 1 << 15);
        let mut n = 5000;
        while d.running && n > 0 {
            d.run(&mut n);
        }
        assert!(!d.running, "It never ended.");
        d
    }

    #[test]
    fn sums() {
        // RX and RY from M0 and M1, multiplied, twice over and added up; the answer's top half to M2.
        let mut d = Dsp::new();
        for (i, v) in [3 << 16, 5 << 16, (-2i32 << 16) as u32, 7 << 16].into_iter().enumerate() {
            d.data[(i & 1) << 6 | i >> 1] = v;
        }
        let xy = 1 << 25 | 4 << 20 | 1 << 19 | 5 << 14;
        let program = [
            xy | 1 << 17,                               // MOV MC0,X  MOV MC1,Y  CLR A
            xy | 2 << 23,                               // MOV MC0,X  MOV MUL,P  MOV MC1,Y
            6 << 26 | 2 << 23 | 2 << 17,                // AD2  MOV MUL,P  MOV ALU,A
            6 << 26 | 2 << 17 | 3 << 12 | 2 << 8 | 10,  // AD2  MOV ALU,A  MOV ALH,MC2
            0xF000_0000,
        ];
        d.program[..5].copy_from_slice(&program);
        assert_eq!(disassemble(program[1]), "MOV MC0,X  MOV MUL,P  MOV MC1,Y");
        d.set_control(1 << 16 | 1 << 15);
        let mut n = 100;
        d.run(&mut n);
        assert_eq!((d.data[128], d.ended, d.ct[2]), (1 << 16, true, 1));
    }

    #[test]
    fn loops_and_jumps() {
        // Six times round one instruction, counting into M0; then a loop with BTM, and the instruction after a jump.
        let d = run(&[
            0x8000_0000 | 10 << 26 | 5,                 // MVI #5,LOP
            0xE800_0000,                                // LPS
            1 << 12 | 9,                                // MOV #9,MC0
            0x8000_0000 | 10 << 26 | 2,                 // MVI #2,LOP
            1 << 12 | 11 << 8 | 5,                      // MOV #5,TOP
            1 << 12 | 1 << 8 | 7,                       // MOV #7,MC1
            0xE000_0000,                                // BTM
            1 << 12 | 2 << 8 | 1,                       // MOV #1,MC2: and this goes each time too
            0xD000_0000 | 12,                           // JMP $0C
            1 << 12 | 3 << 8 | 1,                       // MOV #1,MC3: still done
            1 << 12 | 3 << 8 | 2,                       // not this
            0,
            0xF000_0000,
        ]);
        assert_eq!(d.ct, [6, 3, 3, 1]);
        assert_eq!((d.data[5], d.data[6], d.data[192]), (9, 0, 1));
    }
}
