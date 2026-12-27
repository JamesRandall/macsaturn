//! Everything the two SH-2s share: memory, the SCU between the buses, and
//! what's on them; and when each thing on the board next has something to do.

use crate::cd::CdBlock;
use crate::dsp::{Dsp, Stop};
use crate::scsp::{RATE, Scsp};
use crate::sh2::{self, put, take};
use crate::smpc::{Act, Smpc};
use crate::state::{State, Sync};
use crate::vdp1::Vdp1;
use crate::vdp2::Vdp2;

pub const BIOS: usize = 512 << 10;
pub const LOW: usize = 1 << 20;
pub const HIGH: usize = 1 << 20;
pub const BACKUP: usize = 32 << 10;
const NEVER: u64 = u64::MAX;

/// What's in the cartridge slot.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum CartKind {
    #[default]
    Nothing,
    Backup,
    Ram1,
    Ram4,
}
impl CartKind {
    pub fn name(self) -> &'static str {
        match self { CartKind::Nothing => "none", CartKind::Backup => "backup", CartKind::Ram1 => "ram1", CartKind::Ram4 => "ram4" }
    }
    pub fn named(n: &str) -> Option<CartKind> {
        [CartKind::Nothing, CartKind::Backup, CartKind::Ram1, CartKind::Ram4].into_iter().find(|k| k.name() == n)
    }
    pub fn size(self) -> usize {
        match self { CartKind::Nothing => 0, CartKind::Backup => 512 << 10, CartKind::Ram1 => 1 << 20, CartKind::Ram4 => 4 << 20 }
    }
    /// What it says it is.
    fn id(self) -> u8 {
        match self { CartKind::Nothing => 0xFF, CartKind::Backup => 0x21, CartKind::Ram1 => 0x5A, CartKind::Ram4 => 0x5C }
    }
}

/// The SCU's interrupts: what each is called, its vector and its level.
pub const INTERRUPTS: [(&str, u8, u8); 17] = [
    ("VBlank-IN", 0x40, 15), ("VBlank-OUT", 0x41, 14), ("HBlank-IN", 0x42, 13), ("Timer 0", 0x43, 12), ("Timer 1", 0x44, 11), ("DSP end", 0x45, 10), ("Sound request", 0x46, 9), ("SMPC", 0x47, 8), ("Pad", 0x48, 8), ("DMA level 2 end", 0x49, 6), ("DMA level 1 end", 0x4A, 6),
    ("DMA level 0 end", 0x4B, 5), ("DMA illegal", 0x4C, 3), ("VDP1 drawing end", 0x4D, 2), ("?", 0x4E, 0), ("?", 0x4F, 0), ("CD block", 0x50, 7),
];
const VBLANK_IN: u32 = 0;
const VBLANK_OUT: u32 = 1;
const HBLANK_IN: u32 = 2;
const TIMER0: u32 = 3;
const TIMER1: u32 = 4;
const DSP_END: u32 = 5;
const SOUND: u32 = 6;
const SMPC: u32 = 7;
const ILLEGAL: u32 = 12;
const DRAWN: u32 = 13;
const CD: u32 = 16;

#[derive(Default)]
pub struct Scu {
    /// Three levels of DMA: where from, where to, how much, the steps, whether it's on, and how it's started.
    pub dma: [[u32; 6]; 3],
    pub dma_end: [u64; 3],
    pub mask: u32,
    pub status: u32,
    /// Asked for and not yet taken.
    pub pending: u32,
    pub t0: u32,
    pub t1: u32,
    pub timer_mode: u32,
    lines: u32,
    pub t1_due: u64,
    pub others: [u32; 5],
    /// The second processor's own two: blanking down and across.
    slave: u8,
    irq: (u8, u8),
    dsp_at: u64,
}
crate::sync_fields!(Scu { dma, dma_end, mask, status, pending, t0, t1, timer_mode, lines, t1_due, others, slave, irq, dsp_at });

/// Something memory's been used for by something other than a processor's own instructions.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Seen {
    pub who: &'static str,
    pub address: u32,
    pub size: u32,
    pub write: bool,
    pub value: u32,
}

pub struct Bus {
    pub bios: Vec<u8>,
    pub low: Vec<u8>,
    pub high: Vec<u8>,
    pub backup: Vec<u8>,
    pub backup_writes: u64,
    pub cart: Vec<u8>,
    pub cart_kind: CartKind,
    pub cart_writes: u64,
    pub scu: Scu,
    pub dsp: Dsp,
    pub smpc: Smpc,
    pub vdp1: Vdp1,
    pub vdp2: Vdp2,
    pub scsp: Scsp,
    pub cd: CdBlock,
    /// Clocks a second, and in each line; and lines in each frame.
    pub hz: u64,
    pub line_time: u64,
    pub total: usize,
    /// When this line began, which it is, and whether it's got to its blank.
    pub line_at: u64,
    pub y: usize,
    pub hblank: bool,
    pub frames: u64,
    /// The earliest of everything below.
    pub next: u64,
    /// When the next sample's due, in 65,536ths of a clock.
    sound_at: u64,
    pub acts: Vec<Act>,
    /// A processor's been called by the other: the first, then the second.
    pub called: [bool; 2],
    /// Something's changed that they should look at.
    pub attend: bool,
    pub watching: bool,
    pub seen: Vec<Seen>,
    pub who: &'static str,
    /// Times something's been looked for where there's nothing.
    pub strays: u64,
    /// The BIOS is ours, and may call out.
    pub ours: bool,
    /// A program to start in place of a disc, and whether to be quick about it.
    pub program: crate::bios::Held,
    pub hurry: bool,
}

impl Sync for Bus {
    fn sync(&mut self, s: &mut State) {
        s.bytes(&mut self.low);
        s.bytes(&mut self.high);
        s.bytes(&mut self.backup);
        self.backup_writes.sync(s);
        s.bytes(&mut self.cart);
        self.cart_writes.sync(s);
        self.scu.sync(s);
        self.dsp.sync(s);
        self.smpc.sync(s);
        self.vdp1.sync(s);
        self.vdp2.sync(s);
        self.scsp.sync(s);
        self.cd.sync(s);
        self.hz.sync(s);
        self.line_time.sync(s);
        self.total.sync(s);
        self.line_at.sync(s);
        self.y.sync(s);
        self.hblank.sync(s);
        self.frames.sync(s);
        self.next.sync(s);
        self.sound_at.sync(s);
        self.called.sync(s);
        self.attend.sync(s);
        self.strays.sync(s);
        if s.loading() {
            self.acts.clear();
        }
    }
}

impl Bus {
    pub fn new(bios: Vec<u8>, area: u8, pal: bool) -> Bus {
        let mut b = Bus {
            bios, low: vec![0; LOW], high: vec![0; HIGH], backup: vec![0; BACKUP], backup_writes: 0, cart: vec![], cart_kind: CartKind::Nothing, cart_writes: 0, scu: Scu::default(), dsp: Dsp::new(), smpc: Smpc::new(area), vdp1: Vdp1::new(), vdp2: Vdp2::new(pal),
            scsp: Scsp::new(), cd: CdBlock::new(), hz: 0, line_time: 0, total: 0, line_at: 0, y: 0, hblank: false, frames: 0, next: 0, sound_at: 0, acts: vec![], called: [false; 2], attend: false, watching: false, seen: vec![], who: "", strays: 0, ours: false, program: None, hurry: false,
        };
        b.bios.resize(BIOS, 0);
        b.clock(false);
        b.reset(0);
        b
    }
    /// The two speeds it goes at, for lines of 352 dots and of 320.
    pub fn clock(&mut self, wide: bool) {
        let pal = self.vdp2.pal;
        self.hz = match (wide, pal) { (true, false) => 28_636_364, (false, false) => 26_874_100, (true, true) => 28_437_500, (false, true) => 26_687_500 };
        self.line_time = if wide { 1820 } else { 1708 };
        self.total = if pal { 313 } else { 263 };
        self.smpc.wide = wide;
    }
    /// Everything but the CD, and what's in memory.
    pub fn reset(&mut self, now: u64) {
        self.scu = Scu { mask: 0xBFFF, t1_due: NEVER, dma_end: [NEVER; 3], dsp_at: now, ..Default::default() };
        self.scu.dma.iter_mut().for_each(|d| (d[3], d[5]) = (0x101, 7));
        self.dsp = Dsp::new();
        self.vdp1.reset();
        self.vdp2.reset();
        self.scsp.reset();
        self.smpc.sound = false;
        self.next = now;
        self.attend = true;
    }

    // MARK: Memory

    #[inline(always)]
    fn stray(&mut self) -> u32 {
        self.strays += 1;
        0
    }

    #[inline(never)]
    fn slow_read<const N: u32>(&mut self, a: u32, now: &mut u64) -> u32 {
        match a >> 20 {
            0 => {
                *now += 8 * N as u64;
                take::<N>(&self.bios, (a & 0x7_FFFF) as usize)
            }
            1 if a & 0x8_0000 == 0 => {
                *now += 12 * N as u64;
                (0..N).fold(0, |v, i| v << 8 | self.smpc.read(a + i) as u32)
            }
            1 => {
                *now += 12 * N as u64;
                // (Only every other byte's there.)
                (0..N).fold(0, |v, i| v << 8 | if (a + i) & 1 != 0 { self.backup[(a + i) as usize >> 1 & (BACKUP - 1)] as u32 } else { 0xFF })
            }
            2 | 3 => {
                *now += 6 + 3 * N as u64;
                take::<N>(&self.low, (a & 0xF_FFFF) as usize)
            }
            0x20..=0x4F => {
                *now += 6 + 4 * N as u64;
                (0..N).fold(0, |v, i| v << 8 | self.cart_byte(a + i) as u32)
            }
            0x58 => {
                *now += 10 + 4 * N as u64;
                self.words::<N>(a, |b, a| b.read_cd(a))
            }
            0x5A | 0x5B => {
                *now += 20 + 6 * N as u64;
                self.sound(*now);
                self.words::<N>(a, |b, a| if a & 0x10_0000 == 0 { b.scsp.chip.ram[(a >> 1) as usize & 0x3_FFFF] } else { b.scsp.chip.read(a & 0xFFE) })
            }
            0x5C => {
                *now += 14 + 4 * N as u64;
                if a & 0x8_0000 == 0 { self.words::<N>(a, |b, a| b.vdp1.vram[(a >> 1) as usize & 0x3_FFFF]) } else { self.words::<N>(a, |b, a| b.vdp1.frames[b.vdp1.drawing][(a >> 1) as usize & 0x1_FFFF]) }
            }
            0x5D => {
                *now += 16;
                self.words::<N>(a, |b, a| b.vdp1.read((a >> 1) as usize & 15))
            }
            0x5E => {
                *now += 16 + 4 * N as u64;
                self.words::<N>(a, |b, a| b.vdp2.vram[(a >> 1) as usize & 0x3_FFFF])
            }
            0x5F => {
                *now += 16;
                match a >> 16 & 15 {
                    0..=7 => self.words::<N>(a, |b, a| b.vdp2.cram[(a >> 1) as usize & 0x7FF]),
                    8..=0xB => {
                        let t = *now;
                        self.words::<N>(a, |b, a| b.read_vdp2(a & 0x1FE, t))
                    }
                    0xE => {
                        let v = self.read_scu(a & 0xFC, *now);
                        v >> ((4 - N - (a & 3)) * 8) & (u32::MAX >> (32 - N * 8))
                    }
                    _ => self.stray(),
                }
            }
            0x10..=0x1F => 0,
            _ => self.stray(),
        }
    }
    /// Some sixteen-bit thing, read a byte, a word or two words at a time.
    #[inline(always)]
    fn words<const N: u32>(&mut self, a: u32, f: impl Fn(&mut Bus, u32) -> u16) -> u32 {
        match N {
            1 => (f(self, a & !1) >> (8 * (!a & 1))) as u32 & 255,
            2 => f(self, a) as u32,
            _ => (f(self, a) as u32) << 16 | f(self, a + 2) as u32,
        }
    }
    /// And written: the value, and which bits of it there are.
    #[inline(always)]
    fn put_words<const N: u32>(&mut self, a: u32, v: u32, mut f: impl FnMut(&mut Bus, u32, u16, u16)) {
        match N {
            1 => f(self, a & !1, v as u16 & 255 | (v as u16) << 8, 0xFF << (8 * (!a & 1))),
            2 => f(self, a, v as u16, 0xFFFF),
            _ => {
                f(self, a, (v >> 16) as u16, 0xFFFF);
                f(self, a + 2, v as u16, 0xFFFF);
            }
        }
    }

    #[inline(never)]
    fn slow_write<const N: u32>(&mut self, a: u32, v: u32, now: &mut u64) {
        let mix = |r: &mut u16, v: u16, m: u16| *r = *r & !m | v & m;
        match a >> 20 {
            1 if a & 0x8_0000 == 0 => {
                *now += 8 * N as u64;
                (0..N).for_each(|i| self.smpc.write(a + i, (v >> ((N - 1 - i) * 8)) as u8, *now));
                self.plan();
            }
            1 => {
                *now += 8 * N as u64;
                for i in 0..N {
                    if (a + i) & 1 != 0 {
                        self.backup[(a + i) as usize >> 1 & (BACKUP - 1)] = (v >> ((N - 1 - i) * 8)) as u8;
                        self.backup_writes += 1;
                    }
                }
            }
            2 | 3 => {
                *now += 4 + N as u64;
                put::<N>(&mut self.low, (a & 0xF_FFFF) as usize, v);
            }
            0x10..=0x17 => (self.called[1], self.attend) = (true, true),
            0x18..=0x1F => (self.called[0], self.attend) = (true, true),
            0x20..=0x4F => {
                *now += 4 + 2 * N as u64;
                (0..N).for_each(|i| self.put_cart(a + i, (v >> ((N - 1 - i) * 8)) as u8));
            }
            0x58 => {
                *now += 8;
                let t = *now;
                self.put_words::<N>(a, v, |b, a, v, _| b.write_cd(a, v, t));
            }
            0x5A | 0x5B => {
                *now += 8 + 2 * N as u64;
                self.sound(*now);
                if a & 0x10_0000 == 0 {
                    self.put_words::<N>(a, v, |b, a, v, m| mix(&mut b.scsp.chip.ram[(a >> 1) as usize & 0x3_FFFF], v, m));
                } else {
                    self.put_words::<N>(a, v, |b, a, v, m| b.scsp.chip.write(a & 0xFFE, v, m));
                    self.sound_request();
                }
            }
            0x5C => {
                *now += 2 + N as u64;
                if a & 0x8_0000 == 0 { self.put_words::<N>(a, v, |b, a, v, m| mix(&mut b.vdp1.vram[(a >> 1) as usize & 0x3_FFFF], v, m)) } else { self.put_words::<N>(a, v, |b, a, v, m| { let d = b.vdp1.drawing; mix(&mut b.vdp1.frames[d][(a >> 1) as usize & 0x1_FFFF], v, m) }) }
            }
            0x5D => {
                *now += 4;
                let t = *now;
                self.put_words::<N>(a, v, |b, a, v, _| b.vdp1.write((a >> 1) as usize & 15, v, t));
                self.plan();
            }
            0x5E => {
                *now += 2 + N as u64;
                self.put_words::<N>(a, v, |b, a, v, m| mix(&mut b.vdp2.vram[(a >> 1) as usize & 0x3_FFFF], v, m));
            }
            0x5F => {
                *now += 4;
                match a >> 16 & 15 {
                    0..=7 => self.put_words::<N>(a, v, |b, a, v, m| { let mut c = b.vdp2.cram[(a >> 1) as usize & 0x7FF]; mix(&mut c, v, m); b.vdp2.write_colour(a as usize & 0xFFF, c) }),
                    8..=0xB => self.put_words::<N>(a, v, |b, a, v, m| if a & 0x1FE < 0x120 { let mut r = b.vdp2.r(a as usize & 0x1FE); mix(&mut r, v, m); if !matches!(a & 0x1FE, 4 | 8 | 10) { b.vdp2.write(a as usize & 0x1FE, r) } }),
                    0xE => {
                        let shift = (4 - N - (a & 3)) * 8;
                        let m = (u32::MAX >> (32 - N * 8)) << shift;
                        self.write_scu(a & 0xFC, v << shift & m, m, *now);
                    }
                    _ => { self.stray(); }
                }
            }
            0 => {}
            _ => { self.stray(); }
        }
    }

    fn cart_byte(&self, a: u32) -> u8 {
        if a & 0x7FF_FFFF == 0x4FF_FFFF {
            return self.cart_kind.id();
        }
        match self.cart_kind {
            CartKind::Backup if a >> 24 == 4 && a & 1 != 0 => self.cart[(a >> 1) as usize & (self.cart.len() - 1)],
            CartKind::Ram4 if a >> 22 == 9 => self.cart[a as usize & 0x3F_FFFF],
            // (Two halves, a little way apart.)
            CartKind::Ram1 if a >> 22 == 9 => self.cart[(a as usize & 0x7_FFFF) | (a as usize >> 21 & 1) << 19],
            _ => 0xFF,
        }
    }
    fn put_cart(&mut self, a: u32, v: u8) {
        match self.cart_kind {
            CartKind::Backup if a >> 24 == 4 && a & 1 != 0 => {
                let n = self.cart.len() - 1;
                self.cart[(a >> 1) as usize & n] = v;
                self.cart_writes += 1;
            }
            CartKind::Ram4 if a >> 22 == 9 => self.cart[a as usize & 0x3F_FFFF] = v,
            CartKind::Ram1 if a >> 22 == 9 => self.cart[(a as usize & 0x7_FFFF) | (a as usize >> 21 & 1) << 19] = v,
            _ => {}
        }
    }
    pub fn set_cart(&mut self, kind: CartKind, contents: Option<Vec<u8>>) {
        self.cart_kind = kind;
        self.cart = contents.unwrap_or_default();
        self.cart.resize(kind.size(), 0);
    }

    fn read_cd(&mut self, a: u32) -> u16 {
        // The data port's in two places.
        if a & 0x8_0000 == 0 { self.cd.read(0) } else { self.cd.read(a & 0x3C) }
    }
    fn write_cd(&mut self, a: u32, v: u16, now: u64) {
        self.cd.write(if a & 0x8_0000 == 0 { 0 } else { a & 0x3C }, v, now);
        self.cd_request();
        self.plan();
    }
    fn cd_request(&mut self) {
        // (It asks for as long as there's a reason to.)
        if self.cd.asking() {
            if self.scu.status >> CD & 1 == 0 { self.raise(CD) }
        } else {
            self.scu.status &= !(1 << CD);
            if self.scu.pending >> CD & 1 != 0 {
                self.scu.pending &= !(1 << CD);
                self.decide();
            }
        }
    }

    fn read_vdp2(&mut self, a: u32, now: u64) -> u16 {
        // Reading this notes where the beam is, unless something outside's to do that.
        if a == 2 && self.vdp2.r(2) & 0x200 == 0 {
            self.latch(now);
        }
        let v = self.look_vdp2(a);
        if a == 4 {
            self.vdp2.latch_seen = false;
        }
        v
    }
    fn look_vdp2(&self, a: u32) -> u16 {
        match a {
            4 => {
                (self.vdp2.latch_seen as u16) << 9 | (self.vblank() as u16 | !self.vdp2.on() as u16) << 3 | (self.hblank as u16) << 2 | (self.vdp2.odd as u16) << 1 | self.vdp2.pal as u16
            }
            6 => self.vdp2.r(6) & 0x8000,
            8 | 10 => self.vdp2.latched[(a as usize - 8) / 2],
            _ if a < 0x120 => self.vdp2.r(a as usize),
            _ => 0,
        }
    }
    fn latch(&mut self, now: u64) {
        let dots = (now.saturating_sub(self.line_at) / 4) as u16;
        let y = self.y as u16;
        self.vdp2.latched = [if self.vdp2.wide() { dots * 2 } else { dots << 1 } & 0x3FF, if self.vdp2.double() { y << 1 | self.vdp2.odd as u16 } else { y } & 0x3FF];
        self.vdp2.latch_seen = true;
    }
    pub fn vblank(&self) -> bool {
        self.y >= self.vdp2.lines()
    }

    // MARK: The SCU

    pub fn read_scu(&mut self, a: u32, now: u64) -> u32 {
        match a {
            0x80 => { self.run_dsp(now); self.dsp.control() }
            0x8C => { self.run_dsp(now); self.dsp.data_port(None) }
            _ => self.look_scu(a),
        }
    }
    pub fn look_scu(&self, a: u32) -> u32 {
        match a {
            0..=0x57 if a & 0x1F < 0x18 => self.scu.dma[a as usize >> 5][a as usize >> 2 & 7],
            0x7C => (0..3).fold(0, |v, i| v | ((self.scu.dma_end[i] != NEVER) as u32) << (4 + i * 4)) | ((self.dsp.busy > 0) as u32),
            0x80 => self.dsp.look(),
            0x90 => self.scu.t0,
            0x94 => self.scu.t1,
            0x98 => self.scu.timer_mode,
            0xA0 => self.scu.mask,
            0xA4 => self.scu.status,
            0xA8 => self.scu.others[0],
            0xB0 | 0xB4 | 0xB8 => self.scu.others[1 + (a as usize - 0xB0) / 4],
            0xC4 => self.scu.others[4],
            0xC8 => 4,
            _ => 0,
        }
    }
    pub fn write_scu(&mut self, a: u32, v: u32, m: u32, now: u64) {
        let mix = |r: &mut u32, bits: u32| *r = (*r & !m | v) & bits;
        match a {
            0..=0x57 if a & 0x1F < 0x18 => {
                let (l, r) = (a as usize >> 5, a as usize >> 2 & 7);
                mix(&mut self.scu.dma[l][r], [0x7FF_FFFF, 0x7FF_FFFF, if l == 0 { 0xF_FFFF } else { 0xFFF }, 0x107, 0x101, 0x101_0107][r]);
                if r == 4 && v & 0x101 == 0x101 && self.scu.dma[l][5] & 7 == 7 {
                    self.start_dma(l, now);
                }
            }
            0x60 => if v & 1 != 0 { self.scu.dma_end = [NEVER; 3] },
            0x80 => {
                self.run_dsp(now);
                if self.dsp.set_control(v) {
                    self.dsp.running = true;
                    self.dsp_steps(1);
                    self.dsp.running = false;
                }
            }
            0x84 => self.dsp.load_program(v),
            0x88 => self.dsp.port = v as u8,
            0x8C => { self.run_dsp(now); self.dsp.data_port(Some(v)); }
            0x90 => mix(&mut self.scu.t0, 0x3FF),
            0x94 => mix(&mut self.scu.t1, 0x1FF),
            0x98 => mix(&mut self.scu.timer_mode, 0x101),
            0xA0 => {
                mix(&mut self.scu.mask, 0xBFFF);
                self.decide();
            }
            // Cleared by writing 0.
            0xA4 => {
                self.scu.status &= v | !m;
                self.scu.pending &= v | !m;
                self.decide();
            }
            0xA8 => mix(&mut self.scu.others[0], 1),
            0xB0 | 0xB4 | 0xB8 => mix(&mut self.scu.others[1 + (a as usize - 0xB0) / 4], u32::MAX),
            0xC4 => mix(&mut self.scu.others[4], 1),
            _ => {}
        }
    }

    pub fn raise(&mut self, which: u32) {
        self.scu.status |= 1 << which;
        self.scu.pending |= 1 << which;
        self.decide();
    }
    fn decide(&mut self) {
        let mask = self.scu.mask & 0x3FFF | if self.scu.mask & 0x8000 != 0 { 0xFFFF_0000 } else { 0 } | 0xC000;
        let on = self.scu.pending & !mask;
        self.scu.irq = (0..17).filter(|i| on >> i & 1 != 0).map(|i| INTERRUPTS[i]).fold((0, 0), |b, i| if i.2 > b.0 { (i.2, i.1) } else { b });
        self.attend = true;
    }

    /// Which of the buses somewhere's on: A's, B's, or the processors'.
    fn side(a: u32) -> Option<u8> {
        match a >> 20 { 0x20..=0x58 => Some(0), 0x5A..=0x5F if a < 0x5FC_0000 => Some(1), 0x60..=0x7F => Some(2), _ => None }
    }
    fn start_dma(&mut self, l: usize, now: u64) {
        let [from, to, count, add, _, mode] = self.scu.dma[l];
        let mut time = 8;
        let whole = |n: u32, l: usize| if n == 0 { if l == 0 { 0x10_0000 } else { 0x1000 } } else { n };
        if mode & 1 << 24 != 0 {
            // From a list of them, each one's size, where to, and where from; the last has the top bit set.
            let mut at = to;
            for _ in 0..0x1_0000 {
                let [n, to, from] = [0, 4, 8].map(|o| self.quiet::<4>(at + o));
                time += 12 + self.transfer(from & 0x7FF_FFFF, to & 0x7FF_FFFF, whole(n & if l == 0 { 0xF_FFFF } else { 0xFFF }, l), add, now).2;
                at += 12;
                if from >> 31 != 0 {
                    break;
                }
            }
            if mode & 0x100 != 0 {
                self.scu.dma[l][1] = at;
            }
        } else {
            let (f, t, n) = self.transfer(from, to, whole(count, l), add, now);
            time += n;
            if mode & 0x1_0000 != 0 { self.scu.dma[l][0] = f }
            if mode & 0x100 != 0 { self.scu.dma[l][1] = t }
        }
        self.scu.dma_end[l] = now + time;
        self.plan();
    }
    /// Moves some memory from one bus to another. Where it got to in each, and how long it took.
    fn transfer(&mut self, from: u32, to: u32, count: u32, add: u32, now: u64) -> (u32, u32, u64) {
        let (a, b) = (Self::side(from), Self::side(to));
        if a.is_none() || b.is_none() || a == b {
            // (It can only go between buses.)
            self.raise(ILLEGAL);
            return (from, to, 0);
        }
        let step = if add & 0x100 != 0 { 4 } else { 0 };
        let stride = [0, 2, 4, 8, 16, 32, 64, 128][(add & 7) as usize];
        let mut t = now;
        let was = std::mem::replace(&mut self.who, "SCU DMA");
        let (mut f, mut w, mut left) = (from, to, count);
        let mut held = (u32::MAX, 0u32);
        // What comes out is a run of bytes; what goes in goes by words to bus B, and by longs to memory.
        let mut byte = |s: &mut Bus, f: &mut u32, t: &mut u64| {
            if held.0 != *f >> 2 {
                held = (*f >> 2, s.dma_read(*f & !3, t));
            }
            let v = (held.1 >> (24 - (*f & 3) * 8)) as u8;
            *f += 1;
            if *f & 3 == 0 {
                if step == 0 { *f -= 4 }
                held.0 = u32::MAX;
            }
            v
        };
        if b == Some(1) {
            while left > 0 {
                if w & 1 != 0 || left == 1 {
                    let v = byte(self, &mut f, &mut t);
                    self.dma_write::<1>(w, v as u32, &mut t);
                    left -= 1;
                    w = if w & 1 != 0 { (w - 1).wrapping_add(stride) } else { w + 1 };
                    continue;
                }
                let v = (byte(self, &mut f, &mut t) as u32) << 8;
                let v = v | byte(self, &mut f, &mut t) as u32;
                self.dma_write::<2>(w, v, &mut t);
                w = w.wrapping_add(stride);
                left -= 2;
            }
        } else {
            while left > 0 {
                if w & 3 != 0 || left < 4 {
                    let v = byte(self, &mut f, &mut t);
                    self.dma_write::<1>(w, v as u32, &mut t);
                    w += 1;
                    left -= 1;
                    continue;
                }
                let v = if f & 3 == 0 {
                    let v = self.dma_read(f, &mut t);
                    f += step;
                    v
                } else {
                    (0..4).fold(0, |v, _| v << 8 | byte(self, &mut f, &mut t) as u32)
                };
                self.dma_write::<4>(w, v, &mut t);
                w += if stride == 0 { 0 } else { 4 };
                left -= 4;
            }
        }
        self.who = was;
        (f, w, count as u64 * 5 / 4)
    }
    #[inline(always)]
    fn dma_read(&mut self, a: u32, t: &mut u64) -> u32 {
        let v = sh2::Bus::read::<4>(self, a, t);
        if self.watching {
            self.note(a, 4, false, v);
        }
        v
    }
    #[inline(always)]
    fn dma_write<const N: u32>(&mut self, a: u32, v: u32, t: &mut u64) {
        sh2::Bus::write::<N>(self, a, v, t);
        if self.watching {
            self.note(a, N, true, v);
        }
    }
    pub fn note(&mut self, address: u32, size: u32, write: bool, value: u32) {
        let who = self.who;
        self.seen.push(Seen { who, address, size, write, value });
    }
    /// Reads something without its taking any time.
    fn quiet<const N: u32>(&mut self, a: u32) -> u32 {
        let mut t = 0;
        sh2::Bus::read::<N>(self, a & 0x7FF_FFFF, &mut t)
    }

    /// Something's happened that a DMA may be waiting for.
    fn trigger(&mut self, factor: u32, now: u64) {
        for l in 0..3 {
            if self.scu.dma[l][4] & 0x100 != 0 && self.scu.dma[l][5] & 7 == factor {
                self.start_dma(l, now);
            }
        }
    }

    // MARK: The DSP

    /// It runs at half the processors' speed.
    pub fn run_dsp(&mut self, now: u64) {
        let steps = (now.saturating_sub(self.scu.dsp_at) / 2).min(1 << 20) as u32;
        self.scu.dsp_at = self.scu.dsp_at.max(now & !1);
        if self.dsp.running && !self.dsp.paused {
            self.dsp_steps(steps);
        }
    }
    fn dsp_steps(&mut self, mut steps: u32) {
        loop {
            match self.dsp.run(&mut steps) {
                Stop::Done => break,
                Stop::Interrupt => self.raise(DSP_END),
                Stop::Move(m) => {
                    let mut a = m.address & 0x7FF_FFFF;
                    let was = std::mem::replace(&mut self.who, "DSP");
                    let mut t = 0;
                    let words = Self::side(a) == Some(1);
                    let step = if words && !m.inward { [0, 2, 4, 8, 16, 32, 64, 128][m.add as usize] } else if m.add == 0 { 0 } else { 4 };
                    for i in 0..m.count {
                        if m.inward {
                            let v = self.dma_read(a & !3, &mut t);
                            self.dsp.take(&m, i, v);
                            a += step;
                        } else {
                            let v = self.dsp.give(&m);
                            if words {
                                self.dma_write::<2>(a & !1, v >> 16, &mut t);
                                a += step;
                                self.dma_write::<2>(a & !1, v & 0xFFFF, &mut t);
                            } else {
                                self.dma_write::<4>(a & !3, v, &mut t);
                            }
                            a += step;
                        }
                    }
                    self.who = was;
                    self.dsp.moved(&m, a);
                }
            }
        }
    }

    // MARK: Sound

    /// Makes whatever sound there should have been by now.
    #[inline(always)]
    pub fn sound(&mut self, now: u64) {
        while now << 16 >= self.sound_at {
            self.sound_at += (self.hz << 16) / RATE as u64;
            let cd = self.cd.music.pop_front().unwrap_or([0; 2]);
            self.scsp.run(cd);
        }
    }
    pub fn set_sound_clock(&mut self, now: u64) {
        self.sound_at = now << 16;
    }
    pub fn sound_due(&self) -> u64 {
        self.sound_at >> 16
    }
    /// One instruction of the sound processor's, for a debugger. False if it isn't time for one yet.
    pub fn step_sound(&mut self, now: u64) -> bool {
        if now << 16 < self.sound_at {
            return false;
        }
        let cd = &mut self.cd.music;
        if self.scsp.step(|| cd.pop_front().unwrap_or([0; 2])) {
            self.sound_at += (self.hz << 16) / RATE as u64;
        }
        true
    }
    fn sound_request(&mut self) {
        let was = self.scu.status >> SOUND & 1 != 0;
        if self.scsp.chip.asked && !was {
            self.raise(SOUND);
            self.trigger(5, self.line_at);
        } else if !self.scsp.chip.asked && was {
            self.scu.status &= !(1 << SOUND);
        }
    }

    // MARK: Time

    /// Works out when there's next anything to do.
    pub fn plan(&mut self) {
        let video = self.line_at + if self.hblank { self.line_time } else { self.active() };
        let s = &self.scu;
        self.next = video.min(self.smpc.due).min(s.dma_end[0]).min(s.dma_end[1]).min(s.dma_end[2]).min(s.t1_due).min(self.vdp1.due).min(self.cd.next());
    }
    /// How long a line's shown for before its blank.
    fn active(&self) -> u64 {
        if self.line_time == 1820 { 352 * 4 } else { 320 * 4 }
    }

    /// Does everything that's due.
    pub fn run_events(&mut self, now: u64) {
        while self.next <= now {
            let t = self.next;
            for l in 0..3 {
                if self.scu.dma_end[l] <= t {
                    self.scu.dma_end[l] = NEVER;
                    self.raise(11 - l as u32);
                }
            }
            if self.scu.t1_due <= t {
                self.scu.t1_due = NEVER;
                self.raise(TIMER1);
                self.trigger(4, t);
            }
            if self.smpc.due <= t {
                let (act, asks) = self.smpc.finish(t, self.hz);
                self.acts.extend(act);
                self.attend |= act.is_some();
                if asks {
                    self.raise(SMPC);
                }
            }
            if self.vdp1.due <= t && self.vdp1.run(t) {
                self.raise(DRAWN);
                self.trigger(6, t);
            }
            if self.cd.next() <= t {
                self.cd.run(t, self.hz);
                self.cd_request();
            }
            let video = self.line_at + if self.hblank { self.line_time } else { self.active() };
            if video <= t {
                self.beam(t);
            }
            self.plan();
        }
    }

    fn beam(&mut self, now: u64) {
        if !self.hblank {
            self.hblank = true;
            if self.y < self.vdp2.lines() {
                self.vdp2.draw(self.y, &self.vdp1);
            }
            self.run_dsp(now);
            self.raise(HBLANK_IN);
            self.scu.slave |= 1;
            self.trigger(2, now);
            // Timer 0 counts lines from the top; timer 1 counts along each.
            self.scu.lines += 1;
            let met = self.scu.lines == self.scu.t0;
            if self.scu.timer_mode & 1 != 0 {
                if met {
                    self.raise(TIMER0);
                    self.trigger(3, now);
                }
                if self.scu.timer_mode & 0x100 == 0 || met {
                    self.scu.t1_due = now + (self.scu.t1 as u64 * 4).max(1);
                }
            }
            return;
        }
        self.hblank = false;
        self.line_at += self.line_time;
        self.y += 1;
        self.scu.slave &= !1;
        self.sound(now);
        self.sound_request();
        if self.y == self.vdp2.lines() {
            self.frames += 1;
            self.vdp1.vblank_in();
            self.raise(VBLANK_IN);
            self.scu.slave |= 2;
            self.trigger(0, now);
        }
        if self.y >= self.total {
            self.y = 0;
            self.scu.lines = 0;
            self.scu.slave &= !2;
            self.vdp2.frame();
            self.vdp1.frame(now);
            self.raise(VBLANK_OUT);
            self.trigger(1, now);
        }
    }

    // MARK: For a debugger

    /// What's at an address, with nothing changed by looking; nothing if there isn't anything there.
    pub fn look(&self, a: u32) -> Option<u8> {
        let half = |v: u16| (v >> (8 * (!a & 1))) as u8;
        let i = (a >> 1) as usize;
        Some(match a >> 20 {
            0 => self.bios[a as usize & 0x7_FFFF],
            1 if a & 0x8_0000 == 0 => self.smpc.read(a),
            1 => if a & 1 != 0 { self.backup[i & (BACKUP - 1)] } else { 0xFF },
            2 | 3 => self.low[a as usize & 0xF_FFFF],
            0x20..=0x4F => self.cart_byte(a),
            0x58 => half(if a & 0x8_0000 != 0 { self.cd.look(a) } else { 0 }),
            0x5A => half(self.scsp.chip.ram[i & 0x3_FFFF]),
            0x5B => half(self.scsp.chip.read(a & 0xFFE)),
            0x5C if a & 0x8_0000 == 0 => half(self.vdp1.vram[i & 0x3_FFFF]),
            0x5C => half(self.vdp1.frames[self.vdp1.drawing][i & 0x1_FFFF]),
            0x5D => half(if i & 15 < 8 { self.vdp1.regs[i & 15] } else { self.vdp1.read(i & 15) }),
            0x5E => half(self.vdp2.vram[i & 0x3_FFFF]),
            0x5F => match a >> 16 & 15 {
                0..=7 => half(self.vdp2.cram[i & 0x7FF]),
                8..=0xB => half(self.look_vdp2(a & 0x1FE)),
                0xE => (self.look_scu(a & 0xFC) >> (24 - (a & 3) * 8)) as u8,
                _ => return None,
            },
            0x60..=0x7F => self.high[a as usize & 0xF_FFFF],
            _ => return None,
        })
    }
    /// Puts something there, as a processor would.
    pub fn poke(&mut self, a: u32, v: u8) {
        if a >> 20 == 0 {
            self.bios[a as usize & 0x7_FFFF] = v;
            return;
        }
        let mut now = self.line_at;
        sh2::Bus::write::<1>(self, a, v as u32, &mut now);
    }
}

impl sh2::Bus for Bus {
    #[inline(always)]
    fn read<const N: u32>(&mut self, a: u32, now: &mut u64) -> u32 {
        if a >> 25 == 3 {
            *now += 7;
            return take::<N>(&self.high, (a & 0xF_FFFF) as usize);
        }
        self.slow_read::<N>(a, now)
    }
    #[inline(always)]
    fn write<const N: u32>(&mut self, a: u32, v: u32, now: &mut u64) {
        if a >> 25 == 3 {
            *now += 2;
            return put::<N>(&mut self.high, (a & 0xF_FFFF) as usize, v);
        }
        self.slow_write::<N>(a, v, now)
    }
    #[inline(always)]
    fn line(&mut self, a: u32, now: &mut u64) -> [u8; 16] {
        let from = match a >> 20 {
            0x60..=0x7F => {
                *now += 10;
                &self.high[(a & 0xF_FFF0) as usize..]
            }
            2 | 3 => {
                *now += 40;
                &self.low[(a & 0xF_FFF0) as usize..]
            }
            0 => {
                *now += 100;
                &self.bios[(a & 0x7_FFF0) as usize..]
            }
            _ => {
                let mut d = [0; 16];
                for i in 0..4 {
                    let v = self.slow_read::<4>(a + i * 4, now);
                    d[i as usize * 4..i as usize * 4 + 4].copy_from_slice(&v.to_be_bytes());
                }
                return d;
            }
        };
        from[..16].try_into().unwrap()
    }
    #[inline(always)]
    fn irq(&self, slave: bool) -> (u8, u8) {
        if !slave {
            return self.scu.irq;
        }
        if self.scu.slave & 2 != 0 { (6, 0x43) } else if self.scu.slave & 1 != 0 { (2, 0x41) } else { (0, 0) }
    }
    fn copied(&mut self, a: u32, size: u32, write: bool, v: u32) {
        if self.watching {
            self.who = "DMA";
            self.note(a, size, write, v);
        }
    }
    fn call(&mut self, op: u16, r: &mut [u32; 16], now: &mut u64) -> bool {
        self.ours && crate::bios::call(self, op, r, now)
    }
    fn acknowledge(&mut self, slave: bool, vector: u8) {
        if slave {
            self.scu.slave &= if vector == 0x43 { !2 } else { !1 };
            return;
        }
        if let Some(i) = INTERRUPTS.iter().position(|i| i.1 == vector) {
            self.scu.pending &= !(1 << i);
            self.decide();
        }
    }
}
