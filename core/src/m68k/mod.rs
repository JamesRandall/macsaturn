//! The 68000, in its own order of bus accesses and with its own timing.

pub mod disasm;
pub mod isa;
mod ops;

use crate::state::{State, Sync};

/// What the processor's plugged into. Each access takes the time it takes.
pub trait Bus {
    fn read8(&mut self, a: u32) -> u8;
    fn read16(&mut self, a: u32) -> u16;
    fn write8(&mut self, a: u32, v: u8);
    fn write16(&mut self, a: u32, v: u16);
    /// An instruction word. If it isn't `timed`, it's for a debugger.
    fn fetch(&mut self, a: u32, timed: bool) -> u16;
    /// So many of the processor's clocks go by.
    fn idle(&mut self, clocks: u32);
    /// The level of interrupt being asked for.
    fn ipl(&self) -> u8;
    fn acknowledge(&mut self, level: u8) -> u8 {
        24 + level
    }
    /// The RESET instruction.
    fn reset(&mut self) {}
    /// The second half of TAS, which not every machine lets through.
    fn write_locked(&mut self, a: u32, v: u8) {
        self.write8(a, v);
    }
}

/// Something went wrong part way through an instruction, and an exception's been taken for it.
pub struct Fault;
pub type Res<T> = Result<T, Fault>;

#[derive(Clone, Default)]
pub struct Cpu {
    pub d: [u32; 8],
    /// `a[7]` is whichever stack pointer's in use.
    pub a: [u32; 8],
    pub usp: u32,
    pub isp: u32,
    /// Where the instruction is, or as much as has been read of it.
    pub pc: u32,
    /// Its first word, and the one read ahead after it.
    pub ir: u16,
    pub irc: u16,
    pub x: bool,
    pub n: bool,
    pub z: bool,
    pub v: bool,
    pub c: bool,
    pub s: bool,
    /// Trace.
    pub t: bool,
    pub mask: u8,
    pub stopped: bool,
    /// Two address errors at once: only a reset helps.
    pub halted: bool,
    /// The interrupt level as it was at the last fetch.
    ipl: u8,
    last_ipl: u8,
    /// Where the instruction started.
    pub start: u32,
    /// Exceptions taken: interrupts, and all of them.
    pub interrupts: u64,
    pub exceptions: u64,
    /// The last vector taken.
    pub vector: u8,
    in_exception: bool,
    /// How much further on than `pc` an address error now would say it is.
    slip: u32,
    /// The last instruction was traced, and that exception's still to come.
    tracing: bool,
    /// The instruction's first word, once `ir` has moved on.
    op: u16,
    pub instructions: u64,
}

const PROGRAM: u8 = 2;
const DATA: u8 = 1;

impl Cpu {
    pub fn new() -> Cpu {
        Cpu { s: true, mask: 7, ..Default::default() }
    }

    pub fn ccr(&self) -> u16 {
        (self.x as u16) << 4 | (self.n as u16) << 3 | (self.z as u16) << 2 | (self.v as u16) << 1 | self.c as u16
    }
    pub fn set_ccr(&mut self, v: u16) {
        (self.x, self.n, self.z, self.v, self.c) = (v & 16 != 0, v & 8 != 0, v & 4 != 0, v & 2 != 0, v & 1 != 0);
    }
    pub fn sr(&self) -> u16 {
        (self.t as u16) << 15 | (self.s as u16) << 13 | (self.mask as u16) << 8 | self.ccr()
    }
    pub fn set_sr(&mut self, v: u16) {
        self.set_ccr(v);
        self.mask = (v >> 8 & 7) as u8;
        self.t = v & 0x8000 != 0;
        self.supervise(v & 0x2000 != 0);
    }
    /// In or out of supervisor mode, with the stack pointer that goes with it.
    fn supervise(&mut self, on: bool) {
        (self.usp, self.isp) = self.stacks();
        self.s = on;
        self.a[7] = if on { self.isp } else { self.usp };
    }
    /// The stack pointers as they'd be read, whichever's in use.
    pub fn stacks(&self) -> (u32, u32) {
        if self.s { (self.usp, self.a[7]) } else { (self.a[7], self.isp) }
    }
    pub fn set_stack(&mut self, supervisor: bool, v: u32) {
        *if supervisor { &mut self.isp } else { &mut self.usp } = v;
        if supervisor == self.s {
            self.a[7] = v;
        }
    }

    pub fn reset<B: Bus>(&mut self, b: &mut B) {
        *self = Cpu { d: self.d, a: self.a, ..Cpu::new() };
        b.idle(16);
        self.a[7] = (b.read16(0) as u32) << 16 | b.read16(2) as u32;
        self.isp = self.a[7];
        self.pc = (b.read16(4) as u32) << 16 | b.read16(6) as u32;
        self.start = self.pc;
        let _ = self.refill(b);
    }

    /// For debuggers: goes somewhere, and reads what's there.
    pub fn set_pc<B: Bus>(&mut self, b: &mut B, pc: u32) {
        self.stopped = false;
        self.pc = pc & !1;
        self.start = self.pc;
        self.ir = b.fetch(self.pc, false);
        self.irc = b.fetch(self.pc.wrapping_add(2), false);
    }

    // MARK: The bus

    #[inline(always)]
    fn data(&self) -> u8 {
        DATA | (self.s as u8) << 2
    }
    #[inline(always)]
    fn program(&self) -> u8 {
        PROGRAM | (self.s as u8) << 2
    }

    fn read<B: Bus>(&mut self, b: &mut B, a: u32, size: u32) -> Res<u32> {
        self.read_as(b, a, size, self.data())
    }
    fn read_as<B: Bus>(&mut self, b: &mut B, a: u32, size: u32, fc: u8) -> Res<u32> {
        if size > 1 && a & 1 != 0 {
            return Err(self.address_error(b, a, false, fc));
        }
        Ok(match size {
            1 => b.read8(a) as u32,
            2 => b.read16(a) as u32,
            _ => {
                let h = b.read16(a) as u32;
                h << 16 | b.read16(a.wrapping_add(2)) as u32
            }
        })
    }
    fn write<B: Bus>(&mut self, b: &mut B, a: u32, size: u32, v: u32) -> Res<()> {
        if size > 1 && a & 1 != 0 {
            return Err(self.address_error(b, a, true, self.data()));
        }
        match size {
            1 => b.write8(a, v as u8),
            2 => b.write16(a, v as u16),
            _ => {
                b.write16(a, (v >> 16) as u16);
                b.write16(a.wrapping_add(2), v as u16);
            }
        }
        Ok(())
    }
    /// A long, its low word first: how it's done at the end of a read-modify-write.
    fn write_back<B: Bus>(&mut self, b: &mut B, a: u32, size: u32, v: u32) -> Res<()> {
        if size == 4 && a & 1 == 0 {
            b.write16(a.wrapping_add(2), v as u16);
            b.write16(a, (v >> 16) as u16);
            return Ok(());
        }
        self.write(b, a, size, v)
    }

    #[inline(always)]
    fn fetch<B: Bus>(&mut self, b: &mut B, a: u32) -> Res<u16> {
        if a & 1 != 0 {
            return Err(self.address_error(b, a, false, self.program()));
        }
        self.ipl = b.ipl();
        Ok(b.fetch(a, true))
    }

    /// The next word of the instruction.
    #[inline(always)]
    fn ext<B: Bus>(&mut self, b: &mut B) -> Res<u16> {
        let v = self.irc;
        self.pc = self.pc.wrapping_add(2);
        self.irc = self.fetch(b, self.pc.wrapping_add(2))?;
        Ok(v)
    }
    fn ext32<B: Bus>(&mut self, b: &mut B) -> Res<u32> {
        let h = self.ext(b)? as u32;
        Ok(h << 16 | self.ext(b)? as u32)
    }
    /// On to the next instruction.
    #[inline(always)]
    fn prefetch<B: Bus>(&mut self, b: &mut B) -> Res<()> {
        self.pc = self.pc.wrapping_add(2);
        self.ir = self.irc;
        self.irc = self.fetch(b, self.pc.wrapping_add(2))?;
        Ok(())
    }
    /// Reads both words at PC, after a jump.
    fn refill<B: Bus>(&mut self, b: &mut B) -> Res<()> {
        self.ir = self.fetch(b, self.pc)?;
        self.irc = self.fetch(b, self.pc.wrapping_add(2))?;
        Ok(())
    }
    fn jump<B: Bus>(&mut self, b: &mut B, to: u32) -> Res<()> {
        if to & 1 != 0 {
            return Err(self.address_error(b, to, false, self.program()));
        }
        self.pc = to;
        self.refill(b)
    }

    fn push32<B: Bus>(&mut self, b: &mut B, v: u32) -> Res<()> {
        let a = self.a[7].wrapping_sub(4);
        self.write(b, a, 4, v)?;
        self.a[7] = a;
        Ok(())
    }

    // MARK: Exceptions

    fn enter(&mut self) -> u16 {
        let sr = self.sr();
        self.supervise(true);
        self.t = false;
        self.stopped = false;
        self.exceptions += 1;
        sr
    }

    /// Reads the vector and goes there.
    fn vector_to<B: Bus>(&mut self, b: &mut B, vector: u8) -> Res<()> {
        self.vector = vector;
        let to = self.read(b, vector as u32 * 4, 4)?;
        if to & 1 != 0 {
            return Err(self.address_error(b, to, false, PROGRAM | 4));
        }
        self.pc = to;
        self.ir = self.fetch(b, to)?;
        b.idle(2);
        self.irc = self.fetch(b, to.wrapping_add(2))?;
        Ok(())
    }

    fn exception<B: Bus>(&mut self, b: &mut B, vector: u8, pc: u32) -> Res<()> {
        let sr = self.enter();
        // The low word of PC, SR, then the high word.
        let sp = self.a[7].wrapping_sub(6);
        self.a[7] = sp;
        self.write(b, sp.wrapping_add(4), 2, pc & 0xFFFF)?;
        self.write(b, sp, 2, sr as u32)?;
        self.write(b, sp.wrapping_add(2), 2, pc >> 16)?;
        self.vector_to(b, vector)
    }

    /// An exception for this instruction, which never happened.
    fn refuse<B: Bus>(&mut self, b: &mut B, vector: u8) -> Res<()> {
        b.idle(4);
        self.exception(b, vector, self.start)
    }
    fn illegal<B: Bus>(&mut self, b: &mut B) -> Res<()> {
        let vector = match self.ir >> 12 {
            10 => 10,
            15 => 11,
            _ => 4,
        };
        self.refuse(b, vector)
    }
    fn privileged<B: Bus>(&mut self, b: &mut B) -> Res<()> {
        self.refuse(b, 8)
    }
    /// An exception on the way out of an instruction: TRAP, CHK and so on.
    fn trap<B: Bus>(&mut self, b: &mut B, vector: u8) -> Res<()> {
        self.exception(b, vector, self.pc)
    }

    fn address_error<B: Bus>(&mut self, b: &mut B, a: u32, write: bool, fc: u8) -> Fault {
        if self.in_exception {
            // Another while taking one: that's the end.
            self.halted = true;
            return Fault;
        }
        self.in_exception = true;
        self.tracing = false;
        let sr = self.enter();
        b.idle(12);
        if self.long_frame(b, a, write, fc, sr).is_ok() {
            let _ = self.vector_to(b, 3);
        }
        self.in_exception = false;
        Fault
    }
    fn long_frame<B: Bus>(&mut self, b: &mut B, a: u32, write: bool, fc: u8, sr: u16) -> Res<()> {
        let (ir, pc) = (self.op, self.pc.wrapping_add(self.slip));
        let status = ir & 0xFFE0 | (!write as u16) << 4 | fc as u16;
        let sp = self.a[7].wrapping_sub(14);
        self.a[7] = sp;
        self.write(b, sp.wrapping_add(12), 2, pc & 0xFFFF)?;
        self.write(b, sp.wrapping_add(8), 2, sr as u32)?;
        self.write(b, sp.wrapping_add(10), 2, pc >> 16)?;
        self.write(b, sp.wrapping_add(6), 2, ir as u32)?;
        self.write(b, sp.wrapping_add(4), 2, a & 0xFFFF)?;
        self.write(b, sp, 2, status as u32)?;
        self.write(b, sp.wrapping_add(2), 2, a >> 16)
    }

    fn interrupt<B: Bus>(&mut self, b: &mut B, level: u8) -> Res<()> {
        self.start = self.pc;
        self.interrupts += 1;
        let pc = self.pc;
        b.idle(6);
        let sr = self.enter();
        self.mask = level;
        let sp = self.a[7].wrapping_sub(6);
        self.a[7] = sp;
        self.write(b, sp.wrapping_add(4), 2, pc & 0xFFFF)?;
        let vector = b.acknowledge(level);
        b.idle(8);
        self.write(b, sp, 2, sr as u32)?;
        self.write(b, sp.wrapping_add(2), 2, pc >> 16)?;
        self.vector_to(b, vector)
    }

    /// One instruction, or an interrupt.
    #[inline]
    pub fn step<B: Bus>(&mut self, b: &mut B) {
        if self.halted {
            b.idle(8);
            return;
        }
        if std::mem::take(&mut self.tracing) {
            b.idle(4);
            self.stopped = false;
            self.start = self.pc;
            let _ = self.exception(b, 9, self.pc);
            return;
        }
        let level = self.ipl;
        if level > self.mask || level == 7 && self.last_ipl != 7 {
            self.last_ipl = level;
            let _ = self.interrupt(b, level);
            return;
        }
        self.last_ipl = level;
        if self.stopped {
            self.ipl = b.ipl();
            b.idle(4);
            return;
        }
        self.start = self.pc;
        self.op = self.ir;
        self.instructions += 1;
        self.tracing = self.t;
        self.slip = 0;
        let _ = self.execute(b);
    }
}

impl Sync for Cpu {
    fn sync(&mut self, s: &mut State) {
        let mut sr = self.sr();
        (self.usp, self.isp) = self.stacks();
        sr.sync(s);
        self.usp.sync(s);
        self.isp.sync(s);
        self.d.sync(s);
        self.a.sync(s);
        self.pc.sync(s);
        self.ir.sync(s);
        self.irc.sync(s);
        self.stopped.sync(s);
        self.tracing.sync(s);
        self.halted.sync(s);
        self.ipl.sync(s);
        self.last_ipl.sync(s);
        self.start.sync(s);
        self.interrupts.sync(s);
        self.exceptions.sync(s);
        self.vector.sync(s);
        self.instructions.sync(s);
        if s.loading() {
            let a7 = self.a[7];
            self.set_sr(sr);
            self.a[7] = a7;
        }
    }
}
