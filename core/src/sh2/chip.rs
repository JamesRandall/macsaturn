//! What's on the SH7604's chip besides the processor: the free-running
//! timer, the watchdog, the divider, two DMA channels, and what decides
//! between their interrupts. The timers are only brought up to date when
//! someone looks, or when one of them is due to interrupt.

use super::{Bus, DMA_ADDRESS, Sh2};
use crate::sync_fields;

const NEVER: u64 = u64::MAX;

#[derive(Default, Clone)]
pub struct Dmac {
    pub source: u32,
    pub to: u32,
    pub count: u32,
    pub control: u32,
    pub vector: u8,
    pub request: u8,
}
sync_fields!(Dmac { source, to, count, control, vector, request });

#[derive(Default, Clone)]
pub struct Chip {
    pub slave: bool,
    /// When a timer next has an interrupt to ask for.
    pub due: u64,

    // The free-running timer.
    pub frc: u16,
    frc_at: u64,
    pub tier: u8,
    pub ftcsr: u8,
    pub ocra: u16,
    pub ocrb: u16,
    pub ficr: u16,
    pub tcr: u8,
    pub tocr: u8,
    temp: u8,

    // The watchdog, or interval timer.
    pub wtcsr: u8,
    pub wtcnt: u8,
    wt_at: u64,
    pub rstcsr: u8,
    pub bitten: bool,

    // The divider.
    pub dvsr: u32,
    pub dvdnt: [u32; 2],
    pub dvdntu: [u32; 2],
    pub dvcr: u32,
    pub vcrdiv: u32,
    div_done: u64,

    pub dma: [Dmac; 2],
    pub dmaor: u32,
    pub dma_at: u64,

    pub icr: u16,
    pub ipra: u16,
    pub iprb: u16,
    /// Vectors: the serial port's two pairs, the timer's, and the watchdog's.
    pub vcr: [u16; 5],
    pub sbycr: u8,
    /// The serial port, breakpoints and bus set-up, which nothing here depends on.
    pub sci: [u8; 6],
    pub ubc: [u16; 32],
    pub bsc: [u32; 8],
}
sync_fields!(Chip {
    slave, due, frc, frc_at, tier, ftcsr, ocra, ocrb, ficr, tcr, tocr, temp, wtcsr, wtcnt, wt_at, rstcsr, bitten, dvsr, dvdnt, dvdntu, dvcr, vcrdiv, div_done,
    dma, dmaor, dma_at, icr, ipra, iprb, vcr, sbycr, sci, ubc, bsc
});

const FRT_SHIFT: [u32; 4] = [3, 5, 7, 63];
const WDT_SHIFT: [u32; 8] = [1, 6, 7, 8, 9, 10, 12, 13];

impl Chip {
    pub fn new(slave: bool) -> Chip {
        let first = if slave { 0x83F0 } else { 0x03F0 };
        Chip { slave, due: NEVER, tier: 1, ocra: 0xFFFF, ocrb: 0xFFFF, tocr: 0xE0, wtcsr: 0x18, rstcsr: 0x1F, sbycr: 0x60, sci: [0, 0xFF, 0, 0xFF, 0x84, 0], bsc: [first, 0xFC, 0xAAFF, 0, 0, 0, 0, 0], ..Default::default() }
    }
    pub fn start(&mut self, now: u64) {
        (self.frc_at, self.wt_at, self.dma_at) = (now, now, now);
    }

    /// Brings the timers up to `now`, noting what they've passed on the way.
    pub fn catch_up(&mut self, now: u64) {
        let shift = FRT_SHIFT[(self.tcr & 3) as usize];
        let ticks = if shift < 63 { (now >> shift).saturating_sub(self.frc_at >> shift) } else { 0 };
        self.frc_at = self.frc_at.max(now);
        if ticks > 0 {
            let past = |frc: u16, v: u16| { let d = v.wrapping_sub(frc) as u64; ticks >= if d == 0 { 0x1_0000 } else { d } };
            if past(self.frc, self.ocra) {
                self.ftcsr |= 8;
            }
            if past(self.frc, self.ocrb) {
                self.ftcsr |= 4;
            }
            let to = self.frc as u64 + ticks;
            if self.ftcsr & 1 != 0 && self.frc <= self.ocra && to > self.ocra as u64 {
                // It goes back to nought when it meets the first comparison.
                self.frc = ((to - self.ocra as u64 - 1) % (self.ocra as u64 + 1)) as u16;
            } else {
                if to > 0xFFFF {
                    self.ftcsr |= 2;
                }
                self.frc = to as u16;
            }
        }
        let shift = WDT_SHIFT[(self.wtcsr & 7) as usize];
        let ticks = (now >> shift).saturating_sub(self.wt_at >> shift);
        self.wt_at = self.wt_at.max(now);
        if self.wtcsr & 0x20 != 0 && ticks > 0 {
            let to = self.wtcnt as u64 + ticks;
            if to > 0xFF {
                if self.wtcsr & 0x40 != 0 {
                    self.rstcsr |= 0x80;
                    self.bitten |= self.rstcsr & 0x40 != 0;
                } else {
                    self.wtcsr |= 0x80;
                }
            }
            self.wtcnt = to as u8;
        }
    }
    /// Works out when a timer will next want something.
    fn plan(&mut self) {
        self.due = NEVER;
        let shift = FRT_SHIFT[(self.tcr & 3) as usize];
        if shift < 63 {
            let mut when = |v: u16, on: bool| {
                if on {
                    let d = v.wrapping_sub(self.frc) as u64;
                    self.due = self.due.min(((self.frc_at >> shift) + if d == 0 { 0x1_0000 } else { d }) << shift);
                }
            };
            when(self.ocra, self.tier & !self.ftcsr & 8 != 0);
            when(self.ocrb, self.tier & !self.ftcsr & 4 != 0);
            when(0, self.tier & !self.ftcsr & 2 != 0);
        }
        if self.wtcsr & 0x20 != 0 && self.wtcsr & 0x80 == 0 {
            let shift = WDT_SHIFT[(self.wtcsr & 7) as usize];
            self.due = self.due.min(((self.wt_at >> shift) + 0x100 - self.wtcnt as u64) << shift);
        }
    }

    /// The most pressing interrupt from the devices here, and its vector.
    pub fn irq(&self) -> (u8, u8) {
        let mut best = (0, 0);
        let mut ask = |on: bool, level: u16, vector: u32| {
            let level = (level & 15) as u8;
            if on && level > best.0 {
                best = (level, vector as u8 & 0x7F);
            }
        };
        ask(self.dvcr & 3 == 3, self.ipra >> 12, self.vcrdiv);
        for d in &self.dma {
            ask(d.control & 6 == 6, self.ipra >> 8, d.vector as u32);
        }
        ask(self.wtcsr & 0xC0 == 0x80, self.ipra >> 4, (self.vcr[4] >> 8) as u32);
        let f = self.ftcsr & self.tier;
        ask(f & 0x80 != 0, self.iprb >> 8, (self.vcr[2] >> 8) as u32);
        ask(f & 0x0C != 0, self.iprb >> 8, self.vcr[2] as u32);
        ask(f & 2 != 0, self.iprb >> 8, (self.vcr[3] >> 8) as u32);
        best
    }

    /// Whether a DMA channel has something to do.
    #[inline(always)]
    pub fn dma_running(&self) -> bool {
        self.dmaor & 7 == 1 && (self.ready(0) || self.ready(1))
    }
    fn ready(&self, i: usize) -> bool {
        let d = &self.dma[i];
        // (What waits for a signal from outside waits for ever: nothing in a Saturn gives one.)
        d.control & 3 == 1 && d.control & 0x200 != 0
    }

    fn divide(&mut self, now: u64, wide: bool) {
        let n = if wide { ((self.dvdnt[0] as u64) << 32 | self.dvdnt[1] as u64) as i64 } else { self.dvdnt[1] as i32 as i64 };
        let d = self.dvsr as i32 as i64;
        let q = if d == 0 { None } else { n.checked_div(d).filter(|q| *q == *q as i32 as i64) };
        match q {
            Some(q) => {
                self.dvdnt = [(n % d) as u32, q as u32];
                self.div_done = now + 39;
            }
            None => {
                self.dvcr |= 1;
                self.dvdnt = [(n >> 32) as u32, if (n < 0) != (d < 0) { 0x8000_0000 } else { 0x7FFF_FFFF }];
                self.div_done = now + 6;
            }
        }
        self.dvdntu = self.dvdnt;
    }

    fn read8(&mut self, o: u32, look: bool) -> u8 {
        match o {
            0..=5 => self.sci[o as usize],
            0x10 => self.tier | 1,
            0x11 => self.ftcsr,
            0x12 => {
                if !look { self.temp = self.frc as u8 }
                (self.frc >> 8) as u8
            }
            0x13 => if look { self.frc as u8 } else { self.temp },
            0x14 | 0x15 => (if self.tocr & 0x10 == 0 { self.ocra } else { self.ocrb } >> (8 * (0x15 - o))) as u8,
            0x16 => self.tcr,
            0x17 => self.tocr,
            0x18 | 0x19 => (self.ficr >> (8 * (0x19 - o))) as u8,
            0x60 => (self.iprb >> 8) as u8,
            0x61 => self.iprb as u8,
            0x62..=0x69 => (self.vcr[(o as usize - 0x62) / 2] >> (8 * (1 - (o & 1)))) as u8,
            0x71 | 0x72 => self.dma[o as usize - 0x71].request,
            0x80 => self.wtcsr | 0x18,
            0x81 => self.wtcnt,
            0x83 => self.rstcsr | 0x1F,
            0x91 => self.sbycr,
            0xE0 => (self.icr >> 8) as u8 | 0x80,
            0xE1 => self.icr as u8,
            0xE2 => (self.ipra >> 8) as u8,
            0xE3 => self.ipra as u8,
            0xE4 => (self.vcr[4] >> 8) as u8,
            0xE5 => self.vcr[4] as u8,
            _ => 0,
        }
    }
    fn write8(&mut self, o: u32, v: u8) {
        let half = |r: &mut u16| if o & 1 == 0 { *r = *r & 0xFF | (v as u16) << 8 } else { *r = *r & 0xFF00 | v as u16 };
        match o {
            0..=3 => self.sci[o as usize] = v,
            0x10 => self.tier = v & 0x8E | 1,
            // (Flags are only ever cleared, by writing 0.)
            0x11 => self.ftcsr = self.ftcsr & (v | 0x71) & 0x8E | v & 1,
            0x12 => self.temp = v,
            0x13 => self.frc = (self.temp as u16) << 8 | v as u16,
            0x14 | 0x15 => half(if self.tocr & 0x10 == 0 { &mut self.ocra } else { &mut self.ocrb }),
            0x16 => self.tcr = v & 0x83,
            0x17 => self.tocr = 0xE0 | v & 0x13,
            0x60 | 0x61 => half(&mut self.iprb),
            0x62..=0x69 => half(&mut self.vcr[(o as usize - 0x62) / 2]),
            0x71 | 0x72 => self.dma[o as usize - 0x71].request = v & 3,
            0x91 => self.sbycr = v,
            0xE0 | 0xE1 => half(&mut self.icr),
            0xE2 | 0xE3 => half(&mut self.ipra),
            0xE4 | 0xE5 => half(&mut self.vcr[4]),
            _ => {}
        }
    }
    fn read32(&self, o: u32) -> u32 {
        match o {
            0x100 | 0x120 => self.dvsr,
            0x104 | 0x124 | 0x114 | 0x134 => self.dvdnt[1],
            0x108 | 0x128 => self.dvcr,
            0x10C | 0x12C => self.vcrdiv,
            0x110 | 0x130 => self.dvdnt[0],
            0x118 | 0x138 => self.dvdntu[0],
            0x11C | 0x13C => self.dvdntu[1],
            0x140..=0x17F => (self.ubc[(o as usize - 0x140) / 2] as u32) << 16 | self.ubc[(o as usize - 0x140) / 2 + 1] as u32,
            0x180..=0x19F => {
                let d = &self.dma[(o >> 4 & 1) as usize];
                [d.source, d.to, d.count, d.control][(o >> 2 & 3) as usize]
            }
            0x1A0 | 0x1A8 => self.dma[(o >> 3 & 1) as usize].vector as u32,
            0x1B0 => self.dmaor,
            0x1E0..=0x1FF => self.bsc[(o as usize - 0x1E0) / 4],
            _ => 0,
        }
    }
    fn write32(&mut self, o: u32, v: u32, now: u64) {
        match o {
            0x100 | 0x120 => self.dvsr = v,
            0x104 | 0x124 => {
                self.dvdnt = [if v >> 31 != 0 { u32::MAX } else { 0 }, v];
                self.divide(now, false);
            }
            0x108 | 0x128 => self.dvcr = v & 3,
            0x10C | 0x12C => self.vcrdiv = v & 0xFFFF,
            0x110 | 0x130 => self.dvdnt[0] = v,
            0x114 | 0x134 => {
                self.dvdnt[1] = v;
                self.divide(now, true);
            }
            0x118 | 0x138 => self.dvdntu[0] = v,
            0x11C | 0x13C => self.dvdntu[1] = v,
            0x140..=0x17F => {
                self.ubc[(o as usize - 0x140) / 2] = (v >> 16) as u16;
                self.ubc[(o as usize - 0x140) / 2 + 1] = v as u16;
            }
            0x180..=0x19F => {
                if !self.dma_running() {
                    self.dma_at = now;
                }
                let d = &mut self.dma[(o >> 4 & 1) as usize];
                match o >> 2 & 3 {
                    0 => d.source = v,
                    1 => d.to = v,
                    2 => d.count = v & 0xFF_FFFF,
                    _ => d.control = v & 0xFFFD & (d.control | !2) | v & d.control & 2,
                }
            }
            0x1A0 | 0x1A8 => self.dma[(o >> 3 & 1) as usize].vector = v as u8,
            0x1B0 => {
                if !self.dma_running() {
                    self.dma_at = now;
                }
                self.dmaor = v & 9 | self.dmaor & v & 6;
            }
            // (Only a write with A55A in front changes these.)
            0x1E0..=0x1FF if v >> 16 == 0xA55A => {
                let i = (o as usize - 0x1E0) / 4;
                self.bsc[i] = v & 0xFFFF;
                if i == 0 {
                    self.bsc[0] = v & 0x7FFF | (self.slave as u32) << 15;
                }
            }
            _ => {}
        }
    }
    /// A register as a debugger sees it, with nothing changed by looking.
    /// What's there, with nothing changed by looking.
    pub fn peek(&self, o: u32, control: u8) -> u8 {
        let mut c = self.clone();
        match o {
            0x92 => control,
            0..=0xFF => c.read8(o, true),
            _ => (c.read32(o & 0x1FC) >> (24 - (o & 3) * 8)) as u8,
        }
    }
}

impl Sh2 {
    #[inline(never)]
    pub(super) fn read_chip<const N: u32>(&mut self, _b: &mut impl Bus, o: u32) -> u32 {
        if o >= 0x100 {
            if o < 0x140 && o & 0x1C >= 4 && self.now < self.chip.div_done {
                // It waits for the division to be finished.
                self.now = self.chip.div_done;
            }
            let v = self.chip.read32(o & 0x1FC);
            return match N {
                4 => v,
                2 => v >> (16 - (o & 2) * 8) & 0xFFFF,
                _ => v >> (24 - (o & 3) * 8) & 0xFF,
            };
        }
        if o < 0x20 || o >> 4 == 8 {
            self.chip.catch_up(self.now);
        }
        (0..N).fold(0, |v, i| v << 8 | if o + i == 0x92 { self.cache.control } else { self.chip.read8(o + i, false) } as u32)
    }
    #[inline(never)]
    pub(super) fn write_chip<const N: u32>(&mut self, _b: &mut impl Bus, o: u32, v: u32) {
        if o >= 0x100 {
            match N {
                4 => self.chip.write32(o & 0x1FC, v, self.now),
                2 if o < 0x140 || o >= 0x1E0 => self.chip.write32(o & 0x1FC, if o >= 0x1E0 { v & 0xFFFF | 0xA55A_0000 } else { v as u16 as i16 as u32 }, self.now),
                _ => {
                    let shift = 32 - N * 8 - (o & 3) * 8;
                    let mask = (if N == 2 { 0xFFFFu32 } else { 0xFF }) << shift;
                    let old = self.chip.read32(o & 0x1FC);
                    self.chip.write32(o & 0x1FC, old & !mask | v << shift & mask, self.now);
                }
            }
        } else if o >> 4 == 8 {
            // The watchdog's are words with a key in front.
            self.chip.catch_up(self.now);
            let c = &mut self.chip;
            match (o & 2, v >> 8 & 0xFF) {
                (0, 0xA5) => {
                    c.wtcsr = c.wtcsr & v as u8 & 0x80 | v as u8 & 0x7F;
                    if c.wtcsr & 0x20 == 0 {
                        c.wtcnt = 0;
                    }
                }
                (0, 0x5A) => c.wtcnt = v as u8,
                (2, 0xA5) => c.rstcsr &= 0x7F,
                (2, 0x5A) => c.rstcsr = c.rstcsr & 0x9F | v as u8 & 0x60,
                _ => {}
            }
        } else {
            self.chip.catch_up(self.now);
            for i in 0..N {
                let v = (v >> ((N - 1 - i) * 8)) as u8;
                if o + i == 0x92 { self.set_cache_control(v) } else { self.chip.write8(o + i, v) }
            }
        }
        self.chip.plan();
        self.due = 0;
    }

    pub(super) fn tick(&mut self) {
        self.chip.catch_up(self.now);
        self.chip.plan();
    }
    /// The timer's input's been pulled: how each processor calls the other.
    pub fn capture(&mut self, now: u64) {
        self.chip.catch_up(now);
        self.chip.ficr = self.chip.frc;
        self.chip.ftcsr |= 0x80;
        self.due = 0;
    }

    /// Runs the DMA channels up to `until`.
    #[inline(never)]
    pub fn run_dma(&mut self, b: &mut impl Bus, until: u64) {
        let mut first = self.chip.dmaor & 8 != 0;
        while self.chip.dma_running() && self.chip.dma_at < until {
            // (With turns, the channels alternate; otherwise the first goes first.)
            let i = if self.chip.ready(0) && self.chip.ready(1) { let i = (first && self.chip.dma[1].count & 1 != 0) as usize; first = self.chip.dmaor & 8 != 0; i } else { self.chip.ready(1) as usize };
            let d = self.chip.dma[i].clone();
            let mut now = self.chip.dma_at;
            let size = d.control >> 10 & 3;
            let step = [1, 2, 4, 16][size as usize];
            if (d.source | d.to) & (step.min(4) - 1) != 0 {
                self.chip.dmaor |= 4;
                self.pend(DMA_ADDRESS);
                return;
            }
            let (from, to) = (d.source & 0x07FF_FFFF, d.to & 0x07FF_FFFF);
            match size {
                0 => { let v = b.read::<1>(from, &mut now); b.write::<1>(to, v, &mut now); b.copied(from, 1, false, v); b.copied(to, 1, true, v) }
                1 => { let v = b.read::<2>(from, &mut now); b.write::<2>(to, v, &mut now); b.copied(from, 2, false, v); b.copied(to, 2, true, v) }
                2 => { let v = b.read::<4>(from, &mut now); b.write::<4>(to, v, &mut now); b.copied(from, 4, false, v); b.copied(to, 4, true, v) }
                _ => {
                    let l = b.line(from & !15, &mut now);
                    for (k, c) in l.chunks_exact(4).enumerate() {
                        b.write::<4>((to & !3) + k as u32 * 4, u32::from_be_bytes(c.try_into().unwrap()), &mut now);
                    }
                }
            }
            let c = &mut self.chip;
            let moved = |a: u32, how: u32, step: u32| match how & 3 { 1 => a.wrapping_add(step), 2 => a.wrapping_sub(step), _ => a };
            let n = &mut c.dma[i];
            n.source = if size == 3 { d.source.wrapping_add(16) } else { moved(d.source, d.control >> 12, step) };
            n.to = moved(d.to, d.control >> 14, step);
            n.count = d.count.wrapping_sub(if size == 3 { 4 } else { 1 }) & 0xFF_FFFF;
            if n.count == 0 || size == 3 && n.count > 0xFF_FFFC {
                n.count = 0;
                n.control |= 2;
                self.due = 0;
            }
            self.chip.dma_at = now + 1;
            if d.control & 0x10 != 0 {
                // It keeps the bus to itself until it's done.
                self.now = self.now.max(self.chip.dma_at);
            }
        }
    }
    fn pend(&mut self, vector: u8) {
        self.fault = vector;
        self.due = 0;
    }
}
