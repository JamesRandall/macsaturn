//! The SH-2 (SH7604), two of which run the Saturn: its instructions, its
//! cache, and (in chip.rs) the devices on the chip with it.
//!
//! Time is in its own clocks. Instructions take what the manual's pipeline
//! gives them when nothing's in the way, one more where a load's result is
//! wanted at once, and however long memory keeps them waiting.

mod chip;
mod decode;
pub mod disasm;
pub mod isa;

use crate::state::{State, Sync};
use crate::sync_fields;
pub use chip::{Chip, Dmac};
pub use decode::{Op, decode};
use decode::table;

/// What the processor's plugged into. Each access moves `now` on by as long as it waits.
pub trait Bus {
    /// Memory that's flat, without the areas a real SH-2 has: for tests.
    const FLAT: bool = false;
    /// `N` bytes, 1, 2 or 4, from a 27-bit address that's a multiple of `N`.
    fn read<const N: u32>(&mut self, a: u32, now: &mut u64) -> u32;
    fn write<const N: u32>(&mut self, a: u32, v: u32, now: &mut u64);
    /// Sixteen bytes, for the cache.
    fn line(&mut self, a: u32, now: &mut u64) -> [u8; 16];
    /// The level of the interrupt that's being asked for from outside, and its vector.
    fn irq(&self, _slave: bool) -> (u8, u8) {
        (0, 0)
    }
    /// It's been taken.
    fn acknowledge(&mut self, _slave: bool, _vector: u8) {}
    /// Something the processor's own DMA did.
    fn copied(&mut self, _a: u32, _size: u32, _write: bool, _v: u32) {}
    /// An instruction there's no such thing as, in the BIOS: ours has some of its work done outside this way.
    fn call(&mut self, _op: u16, _r: &mut [u32; 16], _now: &mut u64) -> bool {
        false
    }
}

const VALID: u32 = 1;
/// Never a line's address, so nothing's in it.
const NO_LINE: u32 = 1;

pub struct Cache {
    /// An address's top bits and whether it's valid, for four ways of 64 lines.
    pub tags: [[u32; 4]; 64],
    pub lru: [u8; 64],
    pub data: Box<[u8; 4096]>,
    pub control: u8,
}
impl Default for Cache {
    fn default() -> Self {
        Cache { tags: [[0; 4]; 64], lru: [0; 64], data: Box::new([0; 4096]), control: 0 }
    }
}
impl Sync for Cache {
    fn sync(&mut self, s: &mut State) {
        self.tags.sync(s);
        s.bytes(&mut self.lru);
        s.bytes(&mut self.data[..]);
        self.control.sync(s);
    }
}

/// How using each way changes the six bits that say which was used last…
const TOUCH: [(u8, u8); 4] = [(0b000111, 0), (0b011001, 0b100000), (0b101010, 0b010100), (0b111111, 0b001011)];
/// …and which way they say hasn't been for longest.
const OLDEST: [u8; 64] = {
    let mut t = [3u8; 64];
    let mut i = 0;
    while i < 64 {
        t[i] = if i & 0b111000 == 0b111000 {
            0
        } else if i & 0b100110 == 0b000110 {
            1
        } else if i & 0b010101 == 0b000001 {
            2
        } else {
            3
        };
        i += 1;
    }
    t
};

impl Cache {
    #[inline(always)]
    fn find(&self, a: u32) -> Option<usize> {
        let want = a & 0x1FFF_FC00 | VALID;
        let t = &self.tags[(a >> 4 & 63) as usize];
        let hit = (t[0] == want) as u32 | ((t[1] == want) as u32) << 1 | ((t[2] == want) as u32) << 2 | ((t[3] == want) as u32) << 3;
        if hit != 0 { Some(hit.trailing_zeros() as usize) } else { None }
    }
    #[inline(always)]
    fn touch(&mut self, set: usize, way: usize) {
        let (keep, put) = TOUCH[way & 3];
        self.lru[set & 63] = self.lru[set & 63] & keep | put;
    }
    /// Where a way's line is in the data array.
    #[inline(always)]
    fn at(set: usize, way: usize) -> usize {
        (way << 10 | set << 4) & 0xFF0
    }
    fn on(&self) -> bool {
        self.control & 1 != 0
    }
    /// Half of it's plain memory.
    fn two_way(&self) -> bool {
        self.control & 8 != 0
    }
}

#[derive(Default)]
pub struct Sh2 {
    pub r: [u32; 16],
    /// The next instruction, and the one after that: a branch with a delay slot only changes the second.
    pub pc: u32,
    pub npc: u32,
    pub pr: u32,
    pub gbr: u32,
    pub vbr: u32,
    pub mach: u32,
    pub macl: u32,
    pub t: bool,
    pub s: bool,
    pub q: bool,
    pub m: bool,
    pub mask: u8,
    /// Its time, which can be a few clocks past where it was told to stop.
    pub now: u64,
    /// When something needs looking at that isn't an instruction: at once if there's an interrupt.
    due: u64,
    /// No interrupt between this instruction and the next.
    held: bool,
    pub sleeping: bool,
    /// The register the last instruction loaded, as a bit in the top half.
    loaded: u32,
    /// The line of the cache instructions are coming from, and where it is in the data.
    line: u32,
    line_at: usize,
    caching: bool,
    /// Two instructions come at a time when it isn't cached.
    pair: u32,
    pair_at: u32,
    pub slave: bool,
    pub cache: Cache,
    pub chip: Chip,
    pub instructions: u64,
    pub interrupts: u64,
    /// Exceptions that mean something's gone wrong.
    pub crashes: u64,
    /// The last vector taken, and its level if it was an interrupt.
    pub vector: u8,
    pub level: u8,
    /// An exception that's to be taken before the next instruction.
    fault: u8,
    nmi: bool,
}
sync_fields!(Sh2 {
    r, pc, npc, pr, gbr, vbr, mach, macl, t, s, q, m, mask, now, due, held, sleeping, loaded, line, line_at, caching, pair, pair_at, slave, cache, chip,
    instructions, interrupts, crashes, vector, level, fault, nmi
});

pub const ILLEGAL: u8 = 4;
pub const ILLEGAL_SLOT: u8 = 6;
pub const ADDRESS: u8 = 9;
pub const DMA_ADDRESS: u8 = 10;
pub const NMI: u8 = 11;

impl Sh2 {
    pub fn new(slave: bool) -> Sh2 {
        Sh2 { slave, mask: 15, line: NO_LINE, pair_at: NO_LINE, chip: Chip::new(slave), ..Default::default() }
    }

    /// From its reset vectors, at `now`.
    pub fn reset<B: Bus>(&mut self, b: &mut B, now: u64) {
        let (count, slave) = (self.instructions, self.slave);
        let interrupts = self.interrupts;
        *self = Sh2 { now, instructions: count, interrupts, ..Sh2::new(slave) };
        self.chip.start(now);
        self.pc = b.read::<4>(0, &mut self.now);
        self.r[15] = b.read::<4>(4, &mut self.now);
        self.npc = self.pc.wrapping_add(2);
    }

    pub fn sr(&self) -> u32 {
        (self.m as u32) << 9 | (self.q as u32) << 8 | (self.mask as u32) << 4 | (self.s as u32) << 1 | self.t as u32
    }
    pub fn set_sr(&mut self, v: u32) {
        (self.m, self.q, self.s, self.t) = (v & 0x200 != 0, v & 0x100 != 0, v & 2 != 0, v & 1 != 0);
        self.mask = (v >> 4 & 15) as u8;
        self.due = 0;
    }
    /// Goes somewhere else, for debuggers and starting programs.
    pub fn jump(&mut self, pc: u32) {
        (self.pc, self.npc) = (pc & !1, (pc & !1).wrapping_add(2));
        self.sleeping = false;
    }
    /// Whether the next instruction is one in a branch's delay slot.
    pub fn in_slot(&self) -> bool {
        self.npc != self.pc.wrapping_add(2)
    }
    /// Something outside has changed: it should look at its interrupts.
    pub fn attend(&mut self) {
        self.due = 0;
    }
    pub fn raise_nmi(&mut self) {
        self.nmi = true;
        self.due = 0;
    }

    // MARK: Memory

    #[inline(always)]
    fn check<const N: u32>(&mut self, a: u32) -> u32 {
        if N > 1 && a & (N - 1) != 0 {
            self.misaligned();
        }
        a & !(N - 1)
    }
    #[cold]
    fn misaligned(&mut self) {
        self.fault = ADDRESS;
        self.due = 0;
    }

    #[inline(always)]
    pub fn read<const N: u32, B: Bus>(&mut self, b: &mut B, a: u32) -> u32 {
        if B::FLAT {
            return b.read::<N>(a, &mut self.now);
        }
        let a = self.check::<N>(a);
        if a >> 29 == 0 && self.caching {
            let set = (a >> 4 & 63) as usize;
            let way = match self.cache.find(a) {
                Some(w) => w,
                None => match self.fill(b, a, self.cache.control & 4 != 0) {
                    Some(w) => w,
                    None => return b.read::<N>(a & 0x07FF_FFFF, &mut self.now),
                },
            };
            self.cache.touch(set, way);
            return take::<N>(&self.cache.data[..], Cache::at(set, way) | (a & 15) as usize);
        }
        if a >> 30 == 0 {
            return b.read::<N>(a & 0x07FF_FFFF, &mut self.now);
        }
        self.read_inside::<N, B>(b, a)
    }

    #[inline(always)]
    pub fn write<const N: u32, B: Bus>(&mut self, b: &mut B, a: u32, v: u32) {
        if B::FLAT {
            return b.write::<N>(a, v, &mut self.now);
        }
        let a = self.check::<N>(a);
        if a >> 29 == 0 && self.caching {
            if let Some(way) = self.cache.find(a) {
                let set = (a >> 4 & 63) as usize;
                self.cache.touch(set, way);
                put::<N>(&mut self.cache.data[..], Cache::at(set, way) | (a & 15) as usize, v);
            }
        }
        if a >> 30 == 0 {
            return b.write::<N>(a & 0x07FF_FFFF, v, &mut self.now);
        }
        self.write_inside::<N, B>(b, a, v);
    }

    /// Brings a line into the cache, unless it isn't to be replaced for this sort of thing (`not`).
    #[inline(never)]
    fn fill<B: Bus>(&mut self, b: &mut B, a: u32, not: bool) -> Option<usize> {
        let set = (a >> 4 & 63) as usize;
        if not {
            return None;
        }
        let lru = self.cache.lru[set];
        let way = if self.cache.two_way() { if lru & 1 != 0 { 2 } else { 3 } } else { OLDEST[(lru & 63) as usize] as usize };
        let d = b.line(a & 0x07FF_FFF0, &mut self.now);
        let at = Cache::at(set, way);
        self.cache.data[at..at + 16].copy_from_slice(&d);
        self.cache.tags[set][way] = a & 0x1FFF_FC00 | VALID;
        if at == self.line_at {
            self.line = NO_LINE;
        }
        Some(way)
    }

    /// The parts of the address space that are in the chip itself.
    #[inline(never)]
    fn read_inside<const N: u32, B: Bus>(&mut self, b: &mut B, a: u32) -> u32 {
        match a >> 29 {
            2 => {
                self.purge(a);
                0
            }
            3 => {
                let set = (a >> 4 & 63) as usize;
                let tag = self.cache.tags[set][(self.cache.control >> 6) as usize];
                tag & 0x1FFF_FC00 | (self.cache.lru[set] as u32) << 4 | (tag & VALID) << 2
            }
            6 => take::<N>(&self.cache.data[..], (a & 0xFFF) as usize),
            7 if a >= 0xFFFF_FE00 => {
                self.now += 1;
                self.read_chip::<N>(b, a & 0x1FF)
            }
            _ => 0,
        }
    }
    #[inline(never)]
    fn write_inside<const N: u32, B: Bus>(&mut self, b: &mut B, a: u32, v: u32) {
        match a >> 29 {
            2 => self.purge(a),
            3 => {
                let set = (a >> 4 & 63) as usize;
                self.cache.tags[set][(self.cache.control >> 6) as usize] = a & 0x1FFF_FC00 | a >> 2 & VALID;
                self.cache.lru[set] = (v >> 4 & 63) as u8;
                self.line = NO_LINE;
            }
            6 => put::<N>(&mut self.cache.data[..], (a & 0xFFF) as usize, v),
            7 if a >= 0xFFFF_FE00 => self.write_chip::<N>(b, a & 0x1FF, v),
            _ => {}
        }
    }
    fn purge(&mut self, a: u32) {
        let want = a & 0x1FFF_FC00 | VALID;
        for t in &mut self.cache.tags[(a >> 4 & 63) as usize] {
            if *t == want {
                *t &= !VALID;
            }
        }
        self.line = NO_LINE;
    }
    pub(crate) fn set_cache_control(&mut self, v: u8) {
        if v & 0x10 != 0 {
            for t in self.cache.tags.iter_mut().flatten() {
                *t &= !VALID;
            }
            self.cache.lru = [0; 64];
        }
        self.cache.control = v & 0xCF;
        self.caching = self.cache.on();
        self.line = NO_LINE;
        self.pair_at = NO_LINE;
    }
    /// Memory's been changed from outside, by someone who wants this to notice.
    pub fn poked(&mut self, a: u32, v: u8) {
        for from in [0, 0x0800_0000, 0x1000_0000, 0x1800_0000] {
            if let Some(way) = self.cache.find(a & 0x07FF_FFFF | from) {
                self.cache.data[Cache::at((a >> 4 & 63) as usize, way) | (a & 15) as usize] = v;
            }
        }
        self.pair_at = NO_LINE;
    }

    #[inline(always)]
    fn fetch<B: Bus>(&mut self, b: &mut B, a: u32) -> u16 {
        if B::FLAT {
            return b.read::<2>(a, &mut self.now) as u16;
        }
        if a & !15 == self.line {
            let i = (self.line_at | (a & 14) as usize) & 0xFFE;
            return u16::from_be_bytes([self.cache.data[i], self.cache.data[i + 1]]);
        }
        self.fetch_slow(b, a)
    }
    #[inline(never)]
    fn fetch_slow<B: Bus>(&mut self, b: &mut B, a: u32) -> u16 {
        if a >> 29 == 0 && self.caching {
            let set = (a >> 4 & 63) as usize;
            if let Some(way) = self.cache.find(a).or_else(|| self.fill(b, a, self.cache.control & 2 != 0)) {
                self.cache.touch(set, way);
                (self.line, self.line_at) = (a & !15, Cache::at(set, way));
                return take::<2>(&self.cache.data[..], self.line_at | (a & 14) as usize) as u16;
            }
        }
        if a >> 30 == 0 {
            if self.pair_at != a & !3 {
                self.pair = b.read::<4>(a & 0x07FF_FFFC, &mut self.now);
                self.pair_at = a & !3;
            }
            let v = (self.pair >> (16 - (a & 2) * 8)) as u16;
            if a & 2 != 0 {
                // (A loop back to it has to read it again.)
                self.pair_at = NO_LINE;
            }
            return v;
        }
        if a >> 29 == 6 { take::<2>(&self.cache.data[..], (a & 0xFFE) as usize) as u16 } else { 0 }
    }

    // MARK: Exceptions

    /// Takes one: `pc` is where it'll come back to.
    fn exception<B: Bus>(&mut self, b: &mut B, vector: u8, pc: u32) {
        let sr = self.sr();
        self.vector = vector;
        self.r[15] = self.r[15].wrapping_sub(4);
        self.write::<4, B>(b, self.r[15], sr);
        self.r[15] = self.r[15].wrapping_sub(4);
        self.write::<4, B>(b, self.r[15], pc);
        self.pc = self.read::<4, B>(b, self.vbr.wrapping_add(vector as u32 * 4));
        self.npc = self.pc.wrapping_add(2);
        self.loaded = 0;
        self.now += 7;
    }
    #[cold]
    fn illegal<B: Bus>(&mut self, b: &mut B, pc: u32) {
        self.crashes += 1;
        // (In a delay slot, it goes back to where the branch was to go.)
        if self.pc != pc.wrapping_add(2) { self.exception(b, ILLEGAL_SLOT, self.pc) } else { self.exception(b, ILLEGAL, pc) }
    }

    /// What's due that isn't an instruction. True if it did something instead of one.
    #[inline(never)]
    fn service<B: Bus>(&mut self, b: &mut B, until: u64) -> bool {
        if self.now >= self.chip.due {
            self.tick();
        }
        if std::mem::take(&mut self.held) || self.in_slot() {
            // (Straight after the next one.)
            self.due = 0;
            return false;
        }
        if self.fault != 0 {
            self.crashes += 1;
            let v = std::mem::take(&mut self.fault);
            self.exception(b, v, self.pc);
            return true;
        }
        if std::mem::take(&mut self.nmi) {
            self.wake();
            self.exception(b, NMI, self.pc);
            (self.mask, self.level) = (15, 16);
            self.interrupts += 1;
            return true;
        }
        if std::mem::take(&mut self.chip.bitten) {
            // The watchdog wasn't seen to in time.
            let now = self.now;
            self.reset(b, now);
            return true;
        }
        let (mut outer, inner) = (b.irq(self.slave), self.chip.irq());
        let asked = outer.1;
        if self.chip.icr & 1 == 0 {
            // (It makes the vector up itself, from the level.)
            outer.1 = 0x40 + outer.0 / 2;
        }
        let (level, vector) = if outer.0 >= inner.0 && outer.0 > 0 { outer } else { inner };
        if level > self.mask {
            self.wake();
            if (level, vector) == outer {
                b.acknowledge(self.slave, asked);
            }
            self.now += 5;
            self.exception(b, vector, self.pc);
            self.mask = level;
            self.level = level;
            self.interrupts += 1;
            // (There may be another, more pressing.)
            self.due = 0;
            return true;
        }
        self.due = self.chip.due;
        if self.sleeping {
            self.now = self.now.max(until.min(self.due));
            return true;
        }
        false
    }
    fn wake(&mut self) {
        self.sleeping = false;
    }

    // MARK: Instructions

    /// One instruction, or an interrupt; or if it's asleep, on to `until`.
    #[inline(always)]
    pub fn step<B: Bus>(&mut self, b: &mut B, until: u64) {
        if self.now >= self.due && self.service(b, until) {
            return;
        }
        let pc = self.pc;
        let op = self.fetch(b, pc) as u32;
        self.pc = self.npc;
        self.npc = self.npc.wrapping_add(2);
        self.instructions += 1;
        let d = table()[op as usize];
        // (One more if it uses what the last one loaded.)
        self.now += 1 + (d & self.loaded != 0) as u64;
        self.loaded = 0;
        self.execute(b, pc, op, d as u8);
    }

    #[inline(always)]
    pub fn run<B: Bus>(&mut self, b: &mut B, until: u64) {
        while self.now < until {
            self.step(b, until);
        }
    }

    #[inline(always)]
    fn load(&mut self, n: usize, v: u32) {
        self.r[n & 15] = v;
        self.loaded = 0x1_0000 << (n & 15);
    }
    /// A branch whose delay slot runs first.
    #[inline(always)]
    fn branch(&mut self, to: u32) {
        self.npc = to;
        self.now += 1;
    }

    #[inline(always)]
    fn execute<B: Bus>(&mut self, b: &mut B, pc: u32, op: u32, id: u8) {
        let n = (op >> 8 & 15) as usize;
        let m = (op >> 4 & 15) as usize;
        let d4 = op & 15;
        let d8 = op & 255;
        macro_rules! rd {
            ($size:literal, $a:expr) => {{
                let a = $a;
                self.read::<$size, B>(b, a)
            }};
        }
        macro_rules! wr {
            ($size:literal, $a:expr, $v:expr) => {{
                let (a, v) = ($a, $v);
                self.write::<$size, B>(b, a, v)
            }};
        }
        // Where PC says it is: two instructions on, or after a branch, one past where it's going.
        let here = self.pc.wrapping_add(2);
        // SAFETY: the table is only ever made from `Op`s.
        let id: Op = unsafe { std::mem::transmute(id) };
        match id {
            Op::Nop => {}
            Op::MovRR => self.r[n] = self.r[m],
            Op::MovI => self.r[n] = op as u8 as i8 as u32,
            Op::MovWPc => {
                let v = rd!(2, here.wrapping_add(d8 * 2));
                self.load(n, v as u16 as i16 as u32)
            }
            Op::MovLPc => {
                let v = rd!(4, (here & !3).wrapping_add(d8 * 4));
                self.load(n, v)
            }
            Op::MovBS => wr!(1, self.r[n], self.r[m]),
            Op::MovWS => wr!(2, self.r[n], self.r[m]),
            Op::MovLS => wr!(4, self.r[n], self.r[m]),
            Op::MovBL => {
                let v = rd!(1, self.r[m]);
                self.load(n, v as u8 as i8 as u32)
            }
            Op::MovWL => {
                let v = rd!(2, self.r[m]);
                self.load(n, v as u16 as i16 as u32)
            }
            Op::MovLL => {
                let v = rd!(4, self.r[m]);
                self.load(n, v)
            }
            Op::MovBM => {
                let v = self.r[m];
                self.r[n] = self.r[n].wrapping_sub(1);
                wr!(1, self.r[n], v)
            }
            Op::MovWM => {
                let v = self.r[m];
                self.r[n] = self.r[n].wrapping_sub(2);
                wr!(2, self.r[n], v)
            }
            Op::MovLM => {
                let v = self.r[m];
                self.r[n] = self.r[n].wrapping_sub(4);
                wr!(4, self.r[n], v)
            }
            Op::MovBP => {
                let v = rd!(1, self.r[m]);
                self.r[m] = self.r[m].wrapping_add(1);
                self.load(n, v as u8 as i8 as u32)
            }
            Op::MovWP => {
                let v = rd!(2, self.r[m]);
                self.r[m] = self.r[m].wrapping_add(2);
                self.load(n, v as u16 as i16 as u32)
            }
            Op::MovLP => {
                let v = rd!(4, self.r[m]);
                self.r[m] = self.r[m].wrapping_add(4);
                self.load(n, v)
            }
            Op::MovBS4 => wr!(1, self.r[m].wrapping_add(d4), self.r[0]),
            Op::MovWS4 => wr!(2, self.r[m].wrapping_add(d4 * 2), self.r[0]),
            Op::MovLS4 => wr!(4, self.r[n].wrapping_add(d4 * 4), self.r[m]),
            Op::MovBL4 => {
                let v = rd!(1, self.r[m].wrapping_add(d4));
                self.load(0, v as u8 as i8 as u32)
            }
            Op::MovWL4 => {
                let v = rd!(2, self.r[m].wrapping_add(d4 * 2));
                self.load(0, v as u16 as i16 as u32)
            }
            Op::MovLL4 => {
                let v = rd!(4, self.r[m].wrapping_add(d4 * 4));
                self.load(n, v)
            }
            Op::MovBS0 => wr!(1, self.r[n].wrapping_add(self.r[0]), self.r[m]),
            Op::MovWS0 => wr!(2, self.r[n].wrapping_add(self.r[0]), self.r[m]),
            Op::MovLS0 => wr!(4, self.r[n].wrapping_add(self.r[0]), self.r[m]),
            Op::MovBL0 => {
                let v = rd!(1, self.r[m].wrapping_add(self.r[0]));
                self.load(n, v as u8 as i8 as u32)
            }
            Op::MovWL0 => {
                let v = rd!(2, self.r[m].wrapping_add(self.r[0]));
                self.load(n, v as u16 as i16 as u32)
            }
            Op::MovLL0 => {
                let v = rd!(4, self.r[m].wrapping_add(self.r[0]));
                self.load(n, v)
            }
            Op::MovBSG => wr!(1, self.gbr.wrapping_add(d8), self.r[0]),
            Op::MovWSG => wr!(2, self.gbr.wrapping_add(d8 * 2), self.r[0]),
            Op::MovLSG => wr!(4, self.gbr.wrapping_add(d8 * 4), self.r[0]),
            Op::MovBLG => {
                let v = rd!(1, self.gbr.wrapping_add(d8));
                self.load(0, v as u8 as i8 as u32)
            }
            Op::MovWLG => {
                let v = rd!(2, self.gbr.wrapping_add(d8 * 2));
                self.load(0, v as u16 as i16 as u32)
            }
            Op::MovLLG => {
                let v = rd!(4, self.gbr.wrapping_add(d8 * 4));
                self.load(0, v)
            }
            Op::Mova => self.r[0] = (here & !3).wrapping_add(d8 * 4),
            Op::Movt => self.r[n] = self.t as u32,
            Op::SwapB => self.r[n] = self.r[m] & 0xFFFF_0000 | (self.r[m] as u16).swap_bytes() as u32,
            Op::SwapW => self.r[n] = self.r[m].rotate_left(16),
            Op::Xtrct => self.r[n] = self.r[m] << 16 | self.r[n] >> 16,

            Op::Add => self.r[n] = self.r[n].wrapping_add(self.r[m]),
            Op::AddI => self.r[n] = self.r[n].wrapping_add(op as u8 as i8 as u32),
            Op::Addc => {
                let (v, c) = self.r[n].overflowing_add(self.r[m]);
                let (v, d) = v.overflowing_add(self.t as u32);
                (self.r[n], self.t) = (v, c | d);
            }
            Op::Addv => {
                let (v, o) = (self.r[n] as i32).overflowing_add(self.r[m] as i32);
                (self.r[n], self.t) = (v as u32, o);
            }
            Op::CmpEqI => self.t = self.r[0] == op as u8 as i8 as u32,
            Op::CmpEq => self.t = self.r[n] == self.r[m],
            Op::CmpHs => self.t = self.r[n] >= self.r[m],
            Op::CmpGe => self.t = self.r[n] as i32 >= self.r[m] as i32,
            Op::CmpHi => self.t = self.r[n] > self.r[m],
            Op::CmpGt => self.t = self.r[n] as i32 > self.r[m] as i32,
            Op::CmpPl => self.t = self.r[n] as i32 > 0,
            Op::CmpPz => self.t = self.r[n] as i32 >= 0,
            Op::CmpStr => {
                let x = self.r[n] ^ self.r[m];
                self.t = x & 0xFF == 0 || x & 0xFF00 == 0 || x & 0xFF_0000 == 0 || x >> 24 == 0;
            }
            Op::Div1 => {
                let old = self.q;
                self.q = self.r[n] >> 31 != 0;
                let v = self.r[n] << 1 | self.t as u32;
                // (In that order: they can be the same register.)
                self.r[n] = v;
                let s = self.r[m];
                let (v, c) = if old == self.m { v.overflowing_sub(s) } else { v.overflowing_add(s) };
                self.r[n] = v;
                self.q ^= c ^ self.m;
                self.t = self.q == self.m;
            }
            Op::Div0s => {
                self.q = self.r[n] >> 31 != 0;
                self.m = self.r[m] >> 31 != 0;
                self.t = self.q != self.m;
            }
            Op::Div0u => (self.q, self.m, self.t) = (false, false, false),
            Op::DmulS => {
                let v = self.r[n] as i32 as i64 * self.r[m] as i32 as i64;
                self.product(v as u64);
            }
            Op::DmulU => {
                let v = self.r[n] as u64 * self.r[m] as u64;
                self.product(v);
            }
            Op::Dt => {
                self.r[n] = self.r[n].wrapping_sub(1);
                self.t = self.r[n] == 0;
            }
            Op::ExtsB => self.r[n] = self.r[m] as u8 as i8 as u32,
            Op::ExtsW => self.r[n] = self.r[m] as u16 as i16 as u32,
            Op::ExtuB => self.r[n] = self.r[m] & 0xFF,
            Op::ExtuW => self.r[n] = self.r[m] & 0xFFFF,
            Op::MacL => {
                let x = rd!(4, self.r[n]) as i32 as i64;
                self.r[n] = self.r[n].wrapping_add(4);
                let y = rd!(4, self.r[m]) as i32 as i64;
                self.r[m] = self.r[m].wrapping_add(4);
                let sum = ((self.mach as u64) << 32 | self.macl as u64) as i64;
                let v = if self.s {
                    // 48 bits, and no more.
                    let sum = sum << 16 >> 16;
                    sum.saturating_add(x * y).clamp(-(1 << 47), (1 << 47) - 1)
                } else {
                    sum.wrapping_add(x * y)
                };
                (self.mach, self.macl) = ((v >> 32) as u32, v as u32);
                self.now += 2;
            }
            Op::MacW => {
                let x = rd!(2, self.r[n]) as u16 as i16 as i64;
                self.r[n] = self.r[n].wrapping_add(2);
                let y = rd!(2, self.r[m]) as u16 as i16 as i64;
                self.r[m] = self.r[m].wrapping_add(2);
                if self.s {
                    let v = self.macl as i32 as i64 + x * y;
                    if v != v as i32 as i64 {
                        self.mach |= 1;
                    }
                    self.macl = v.clamp(i32::MIN as i64, i32::MAX as i64) as u32;
                } else {
                    let v = (((self.mach as u64) << 32 | self.macl as u64) as i64).wrapping_add(x * y);
                    (self.mach, self.macl) = ((v >> 32) as u32, v as u32);
                }
                self.now += 2;
            }
            Op::MulL => {
                self.macl = self.r[n].wrapping_mul(self.r[m]);
                self.now += 1;
            }
            Op::MulS => self.macl = (self.r[n] as i16 as i32 * self.r[m] as i16 as i32) as u32,
            Op::MulU => self.macl = (self.r[n] & 0xFFFF) * (self.r[m] & 0xFFFF),
            Op::Neg => self.r[n] = self.r[m].wrapping_neg(),
            Op::Negc => {
                let (v, c) = 0u32.overflowing_sub(self.r[m]);
                let (v, d) = v.overflowing_sub(self.t as u32);
                (self.r[n], self.t) = (v, c | d);
            }
            Op::Sub => self.r[n] = self.r[n].wrapping_sub(self.r[m]),
            Op::Subc => {
                let (v, c) = self.r[n].overflowing_sub(self.r[m]);
                let (v, d) = v.overflowing_sub(self.t as u32);
                (self.r[n], self.t) = (v, c | d);
            }
            Op::Subv => {
                let (v, o) = (self.r[n] as i32).overflowing_sub(self.r[m] as i32);
                (self.r[n], self.t) = (v as u32, o);
            }

            Op::And => self.r[n] &= self.r[m],
            Op::AndI => self.r[0] &= d8,
            Op::AndB => self.in_memory(b, |v| v & d8),
            Op::Not => self.r[n] = !self.r[m],
            Op::Or => self.r[n] |= self.r[m],
            Op::OrI => self.r[0] |= d8,
            Op::OrB => self.in_memory(b, |v| v | d8),
            Op::Tas => {
                // (Straight to memory, past the cache.)
                let a = self.r[n];
                let v = if a >> 30 == 0 && !B::FLAT { b.read::<1>(a & 0x07FF_FFFF, &mut self.now) } else { rd!(1, a) };
                self.t = v == 0;
                wr!(1, a, v | 0x80);
                self.now += 3;
            }
            Op::Tst => self.t = self.r[n] & self.r[m] == 0,
            Op::TstI => self.t = self.r[0] & d8 == 0,
            Op::TstB => {
                let v = rd!(1, self.gbr.wrapping_add(self.r[0]));
                self.t = v & d8 == 0;
                self.now += 2;
            }
            Op::Xor => self.r[n] ^= self.r[m],
            Op::XorI => self.r[0] ^= d8,
            Op::XorB => self.in_memory(b, |v| v ^ d8),

            Op::Rotl => {
                self.t = self.r[n] >> 31 != 0;
                self.r[n] = self.r[n].rotate_left(1);
            }
            Op::Rotr => {
                self.t = self.r[n] & 1 != 0;
                self.r[n] = self.r[n].rotate_right(1);
            }
            Op::Rotcl => {
                let v = self.r[n];
                self.r[n] = v << 1 | self.t as u32;
                self.t = v >> 31 != 0;
            }
            Op::Rotcr => {
                let v = self.r[n];
                self.r[n] = v >> 1 | (self.t as u32) << 31;
                self.t = v & 1 != 0;
            }
            Op::Shal => {
                self.t = self.r[n] >> 31 != 0;
                self.r[n] <<= 1;
            }
            Op::Shar => {
                self.t = self.r[n] & 1 != 0;
                self.r[n] = (self.r[n] as i32 >> 1) as u32;
            }
            Op::Shlr => {
                self.t = self.r[n] & 1 != 0;
                self.r[n] >>= 1;
            }
            Op::Shll2 => self.r[n] <<= 2,
            Op::Shlr2 => self.r[n] >>= 2,
            Op::Shll8 => self.r[n] <<= 8,
            Op::Shlr8 => self.r[n] >>= 8,
            Op::Shll16 => self.r[n] <<= 16,
            Op::Shlr16 => self.r[n] >>= 16,

            // (None of these may be in another's delay slot.)
            Op::Bf | Op::Bt | Op::BfS | Op::BtS | Op::Bra | Op::Bsr | Op::Braf | Op::Bsrf | Op::Jmp | Op::Jsr | Op::Rts | Op::Rte | Op::Trapa if self.pc != pc.wrapping_add(2) => self.illegal(b, pc),
            Op::Bf | Op::Bt => {
                if self.t == (id == Op::Bt) {
                    self.pc = here.wrapping_add((op as u8 as i8 as u32) << 1);
                    self.npc = self.pc.wrapping_add(2);
                    self.now += 2;
                }
            }
            Op::BfS | Op::BtS => {
                if self.t == (id == Op::BtS) {
                    self.branch(here.wrapping_add((op as u8 as i8 as u32) << 1));
                }
            }
            Op::Bra => self.branch(here.wrapping_add(((op << 20) as i32 >> 19) as u32)),
            Op::Bsr => {
                self.pr = here;
                self.branch(here.wrapping_add(((op << 20) as i32 >> 19) as u32));
            }
            Op::Braf => self.branch(here.wrapping_add(self.r[n])),
            Op::Bsrf => {
                self.pr = here;
                self.branch(here.wrapping_add(self.r[n]));
            }
            Op::Jmp => self.branch(self.r[n]),
            Op::Jsr => {
                self.pr = here;
                self.branch(self.r[n]);
            }
            Op::Rts => self.branch(self.pr),
            Op::Rte => {
                let to = rd!(4, self.r[15]);
                let sr = rd!(4, self.r[15].wrapping_add(4));
                self.r[15] = self.r[15].wrapping_add(8);
                self.set_sr(sr);
                self.branch(to);
                self.now += 2;
            }
            Op::Trapa => self.exception(b, d8 as u8, self.pc),

            Op::Clrmac => (self.mach, self.macl) = (0, 0),
            Op::Clrt => self.t = false,
            Op::Sett => self.t = true,
            Op::Sleep => {
                self.sleeping = true;
                self.due = 0;
                self.now += 2;
            }
            Op::LdcSr => {
                self.set_sr(self.r[n]);
                self.held = true;
            }
            Op::LdcGbr => self.gbr = self.r[n],
            Op::LdcVbr => self.vbr = self.r[n],
            Op::LdsMach => self.mach = self.r[n],
            Op::LdsMacl => self.macl = self.r[n],
            Op::LdsPr => self.pr = self.r[n],
            Op::StcSr => self.r[n] = self.sr(),
            Op::StcGbr => self.r[n] = self.gbr,
            Op::StcVbr => self.r[n] = self.vbr,
            Op::StsMach => self.r[n] = self.mach,
            Op::StsMacl => self.r[n] = self.macl,
            Op::StsPr => self.r[n] = self.pr,
            Op::LdcSrP | Op::LdcGbrP | Op::LdcVbrP | Op::LdsMachP | Op::LdsMaclP | Op::LdsPrP => {
                let v = rd!(4, self.r[n]);
                self.r[n] = self.r[n].wrapping_add(4);
                match id {
                    Op::LdcSrP => {
                        self.set_sr(v);
                        self.held = true;
                        self.now += 2;
                    }
                    Op::LdcGbrP => (self.gbr, self.now) = (v, self.now + 2),
                    Op::LdcVbrP => (self.vbr, self.now) = (v, self.now + 2),
                    Op::LdsMachP => self.mach = v,
                    Op::LdsMaclP => self.macl = v,
                    _ => self.pr = v,
                }
            }
            Op::StcSrM | Op::StcGbrM | Op::StcVbrM | Op::StsMachM | Op::StsMaclM | Op::StsPrM => {
                let v = match id {
                    Op::StcSrM => self.sr(),
                    Op::StcGbrM => self.gbr,
                    Op::StcVbrM => self.vbr,
                    Op::StsMachM => self.mach,
                    Op::StsMaclM => self.macl,
                    _ => self.pr,
                };
                self.now += matches!(id, Op::StcSrM | Op::StcGbrM | Op::StcVbrM) as u64;
                self.r[n] = self.r[n].wrapping_sub(4);
                wr!(4, self.r[n], v);
            }
            Op::Bad => {
                if pc >= 0x8_0000 || !b.call(op as u16, &mut self.r, &mut self.now) {
                    self.illegal(b, pc);
                }
            }
        }
    }

    #[inline(always)]
    fn product(&mut self, v: u64) {
        (self.mach, self.macl) = ((v >> 32) as u32, v as u32);
        self.now += 1;
    }
    #[inline(always)]
    fn in_memory<B: Bus>(&mut self, b: &mut B, f: impl Fn(u32) -> u32) {
        let a = self.gbr.wrapping_add(self.r[0]);
        let v = self.read::<1, B>(b, a);
        self.write::<1, B>(b, a, f(v));
        self.now += 2;
    }
}

/// Big-endian values from memory. (`at` is always inside: this is how the compiler can tell.)
#[inline(always)]
pub fn take<const N: u32>(d: &[u8], at: usize) -> u32 {
    match N {
        1 => d[at] as u32,
        2 => u16::from_be_bytes(d[at..at + 2].try_into().unwrap()) as u32,
        _ => u32::from_be_bytes(d[at..at + 4].try_into().unwrap()),
    }
}
#[inline(always)]
pub fn put<const N: u32>(d: &mut [u8], at: usize, v: u32) {
    match N {
        1 => d[at] = v as u8,
        2 => d[at..at + 2].copy_from_slice(&(v as u16).to_be_bytes()),
        _ => d[at..at + 4].copy_from_slice(&v.to_be_bytes()),
    }
}
