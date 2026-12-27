//! The sound: the SCSP's 32 slots, each of which plays something from sound
//! RAM and can bend any other's pitch; its DSP, for echoes and the like; and
//! the 68000 that runs it. A CD's sound comes in through it too.
//!
//! Everything goes a sample at a time, 44,100 of them a second: the 68000
//! has 256 clocks, then the slots go round once.

use crate::m68k::{self, Cpu};
use crate::state::{State, Sync, words};
use crate::sync_fields;

pub const RATE: u32 = 44_100;
const CLOCKS: i32 = 256;
const SILENT: u32 = 0x3FF;

#[derive(Clone, Copy, PartialEq, Default, Debug)]
#[repr(u8)]
pub enum Stage {
    Attack,
    Decay,
    Sustain,
    #[default]
    Release,
}

#[derive(Clone)]
pub struct Slot {
    pub on: bool,
    pub stage: Stage,
    /// How much quieter than full, in steps of 3/32 of a decibel.
    pub level: u32,
    /// How far into the sound, in samples with 14 bits after the point.
    phase: u32,
    /// Going backwards, and whether the loop's been reached.
    back: bool,
    looping: bool,
    lfo: u32,
    /// What it last made, for a debugger to draw.
    pub out: i16,
}
impl Default for Slot {
    fn default() -> Slot {
        Slot { on: false, stage: Stage::Release, level: SILENT, phase: 0, back: false, looping: false, lfo: 0, out: 0 }
    }
}
impl Sync for Slot {
    fn sync(&mut self, s: &mut State) {
        let mut stage = self.stage as u8;
        stage.sync(s);
        self.stage = [Stage::Attack, Stage::Decay, Stage::Sustain, Stage::Release][(stage & 3) as usize];
        self.on.sync(s);
        self.level.sync(s);
        self.level &= SILENT;
        self.phase.sync(s);
        self.back.sync(s);
        self.looping.sync(s);
        self.lfo.sync(s);
        self.out.sync(s);
    }
}

/// The effects DSP: 128 steps for every sample.
pub struct Effects {
    pub coef: [u16; 64],
    pub madrs: [u16; 32],
    pub program: [u16; 512],
    pub temp: [i32; 128],
    pub mems: [i32; 32],
    pub mixs: [i32; 16],
    pub efreg: [i16; 16],
    pub exts: [i16; 2],
    dec: u32,
    /// How many steps there's any point in.
    length: usize,
}
impl Default for Effects {
    fn default() -> Self {
        Effects { coef: [0; 64], madrs: [0; 32], program: [0; 512], temp: [0; 128], mems: [0; 32], mixs: [0; 16], efreg: [0; 16], exts: [0; 2], dec: 0, length: 0 }
    }
}
sync_fields!(Effects { coef, madrs, program, temp, mems, mixs, efreg, exts, dec, length });

/// Everything but the 68000: what that's plugged into.
pub struct Chip {
    pub ram: Vec<u16>,
    /// The slots' registers, 16 to each, and those they share.
    pub regs: [u16; 512],
    pub common: [u16; 24],
    pub slots: [Slot; 32],
    /// The last two samples of every slot, for them to bend each other with.
    ring: [i16; 64],
    ring_at: usize,
    pub effects: Effects,
    timers: [u16; 3],
    /// Interrupts for the 68000 and for the SH-2s.
    pub pending: [u16; 2],
    /// The SH-2s' has changed.
    pub asked: bool,
    counter: u32,
    noise: u32,
    /// What the 68000's had of this sample.
    clocks: i32,
    level: u8,
    // Not part of the machine:
    pub muted: u32,
    pub no_cd: bool,
    volume: Box<[u16; 0x400]>,
}
impl Sync for Chip {
    fn sync(&mut self, s: &mut State) {
        words(s, &mut self.ram);
        self.regs.sync(s);
        self.common.sync(s);
        self.slots.sync(s);
        self.ring.sync(s);
        self.ring_at.sync(s);
        self.ring_at &= 63;
        self.effects.sync(s);
        self.effects.length = self.effects.length.min(128);
        self.timers.sync(s);
        self.pending.sync(s);
        self.asked.sync(s);
        self.counter.sync(s);
        self.noise.sync(s);
        self.clocks.sync(s);
        self.level.sync(s);
    }
}

pub struct Scsp {
    pub cpu: Cpu,
    pub chip: Chip,
    pub running: bool,
    /// Samples made, both sides together, for whoever plays them.
    pub out: Vec<[i16; 2]>,
    /// And counted, since the machine was switched on.
    pub samples: u64,
}

/// Which bits of an interrupt register there are: MIDI (in, and out), DMA, the processors' own, three timers, and every sample.
pub const INTERRUPTS: [&str; 11] = ["external 0", "external 1", "external 2", "MIDI in", "DMA", "software", "timer A", "timer B", "timer C", "MIDI out", "sample"];

fn ring_bits(v: i32, bits: u32) -> i32 {
    v << (32 - bits) >> (32 - bits)
}

impl Chip {
    fn new() -> Chip {
        let mut volume = Box::new([0; 0x400]);
        for (i, v) in volume.iter_mut().enumerate().take(0x3C0) {
            *v = (32768.0 * 2f64.powf(-(i as f64) / 64.0)).round() as u16;
        }
        Chip {
            ram: vec![0; 0x4_0000], regs: [0; 512], common: [0; 24], slots: Default::default(), ring: [0; 64], ring_at: 0, effects: Default::default(), timers: [0; 3], pending: [0; 2], asked: false, counter: 0, noise: 0x1_FFFF, clocks: 0, level: 0,
            muted: 0, no_cd: false, volume,
        }
    }

    // MARK: Registers

    /// A register, from either processor: `a` is from 0 to FFF.
    pub fn read(&self, a: u32) -> u16 {
        let i = (a >> 1) as usize;
        match a {
            0..0x400 => self.regs[i],
            0x400..0x430 => match a & 0x3E {
                0 => self.common[0] & 0x30F | 0x10,
                4 => 0x900,
                8 => {
                    let n = (self.common[4] >> 11 & 31) as usize;
                    let s = &self.slots[n];
                    ((self.position(n) >> 12 & 15) as u16) << 7 | (s.stage as u16) << 5 | (s.level >> 5) as u16
                }
                0x20 => self.pending[0],
                0x2C => self.pending[1],
                _ => self.common[i & 0x1F],
            },
            0x600..0x680 => self.ring[(self.ring_at + (i & 63)) & 63] as u16,
            0x700..0x780 => self.effects.coef[i & 63],
            0x780..0x7C0 => self.effects.madrs[i & 31],
            0x800..0xC00 => self.effects.program[i & 511],
            // 24 bits, in two halves: the low eight, then the rest.
            0xC00..0xE00 => { let v = self.effects.temp[(a >> 2 & 127) as usize]; if a & 2 == 0 { v as u16 & 255 } else { (v >> 8) as u16 } }
            0xE00..0xE80 => { let v = self.effects.mems[(a >> 2 & 31) as usize]; if a & 2 == 0 { v as u16 & 255 } else { (v >> 8) as u16 } }
            0xE80..0xEC0 => { let v = self.effects.mixs[(a >> 2 & 15) as usize]; if a & 2 == 0 { v as u16 & 15 } else { (v >> 4) as u16 } }
            0xEC0..0xEE0 => self.effects.efreg[i & 15] as u16,
            0xEE0..0xEE4 => self.effects.exts[i & 1] as u16,
            _ => 0,
        }
    }
    pub fn write(&mut self, a: u32, v: u16, mask: u16) {
        let i = (a >> 1) as usize;
        let mix = |old: u16| old & !mask | v & mask;
        match a {
            0..0x400 => {
                self.regs[i] = mix(self.regs[i]);
                if i & 15 == 0 && self.regs[i] & 0x1000 != 0 && mask & 0xFF00 != 0 {
                    self.regs[i] &= !0x1000;
                    self.keys();
                }
            }
            0x400..0x430 => {
                let k = i & 0x1F;
                let v = mix(if matches!(k, 0x10 | 0x11 | 0x16 | 0x17) { 0 } else { self.common[k] });
                match k {
                    // (A program can only ask for its own; the rest are cleared with the next one along.)
                    0x10 => self.ask(5, v & 0x20 != 0, 0),
                    0x16 => self.ask(5, v & 0x20 != 0, 1),
                    0x11 => self.pending[0] &= !v,
                    0x17 => self.pending[1] &= !v,
                    _ => self.common[k] = v,
                }
                match k {
                    0x0B if v & 0x1000 != 0 => self.dma(),
                    0x0C..=0x0E => self.timers[k - 0x0C] = v << 8,
                    0x0F | 0x11..=0x15 | 0x17 => self.decide(),
                    _ => {}
                }
            }
            0x700..0x780 => self.effects.coef[i & 63] = mix(self.effects.coef[i & 63]),
            0x780..0x7C0 => self.effects.madrs[i & 31] = mix(self.effects.madrs[i & 31]),
            0x800..0xC00 => {
                self.effects.program[i & 511] = mix(self.effects.program[i & 511]);
                self.effects.length = self.effects.program.iter().rposition(|w| *w != 0).map_or(0, |n| n / 4 + 1);
            }
            0xC00..0xE00 => half(&mut self.effects.temp[(a >> 2 & 127) as usize], a, v),
            0xE00..0xE80 => half(&mut self.effects.mems[(a >> 2 & 31) as usize], a, v),
            _ => {}
        }
    }

    fn ask(&mut self, bit: u16, on: bool, only: usize) {
        if on {
            self.pending[only] |= 1 << bit;
            self.decide();
        }
    }
    fn ask_both(&mut self, bit: u16) {
        self.pending[0] |= 1 << bit;
        self.pending[1] |= 1 << bit;
        self.decide();
    }
    /// Works out what level the 68000's being asked at, and whether the SH-2s are.
    fn decide(&mut self) {
        let on = self.pending[0] & self.common[0x0F] & 0x7FF;
        self.level = (0..11).filter(|b| on >> b & 1 != 0).map(|b| {
            let k = b.min(7);
            (0..3).fold(0, |v, i| v | (self.common[0x12 + i] >> k & 1) << i) as u8
        }).max().unwrap_or(0);
        self.asked = self.pending[1] & self.common[0x15] & 0x7FF != 0;
    }

    fn dma(&mut self) {
        let mut a = (self.common[0x09] & 0xFFFE) as u32 | (self.common[0x0A] as u32 >> 12) << 16;
        let mut r = (self.common[0x0A] & 0xFFE) as u32;
        let how = self.common[0x0B];
        for _ in 0..(how >> 1 & 0x7FF) {
            let clear = how & 0x4000 != 0;
            if how & 0x2000 == 0 {
                let v = if clear { 0 } else { self.ram[(a >> 1) as usize & 0x3_FFFF] };
                if r != 0x416 {
                    self.write(r, v, 0xFFFF);
                }
            } else {
                self.ram[(a >> 1) as usize & 0x3_FFFF] = if clear { 0 } else { self.read(r) };
            }
            a += 2;
            r = (r + 2) & 0xFFE;
        }
        self.common[0x0B] &= !0x1000;
        self.ask_both(4);
    }

    /// Every slot that's to start starts, and every one that isn't lets go.
    fn keys(&mut self) {
        for n in 0..32 {
            let on = self.regs[n * 16] & 0x800 != 0;
            let s = &mut self.slots[n];
            if on && (!s.on || s.stage == Stage::Release) {
                *s = Slot { on: true, stage: Stage::Attack, level: 0x280, lfo: if self.regs[n * 16 + 9] & 0x8000 != 0 { 0 } else { s.lfo }, ..Default::default() };
                if self.rate(n, (self.regs[n * 16 + 4] & 31) as u32) >= 62 {
                    self.slots[n].level = 0;
                }
            } else if !on && s.on {
                s.stage = Stage::Release;
            }
        }
    }

    // MARK: Slots

    /// How fast a stage goes, given its number: higher notes' are faster.
    fn rate(&self, n: usize, r: u32) -> u32 {
        if r == 0 {
            return 0;
        }
        let pitch = self.regs[n * 16 + 8];
        let scale = (self.regs[n * 16 + 5] >> 10 & 15) as i32;
        let extra = if scale == 15 { 0 } else { (scale + octave(pitch)).clamp(0, 15) * 2 + (pitch >> 9 & 1) as i32 };
        (r * 2 + extra as u32).min(63)
    }
    fn position(&self, n: usize) -> u32 {
        self.slots[n].phase >> 14
    }

    fn envelope(&mut self, n: usize) {
        let r = &self.regs[n * 16..n * 16 + 16];
        let (d2, d1, ar) = ((r[4] >> 11) as u32, (r[4] >> 6 & 31) as u32, (r[4] & 31) as u32);
        let (low, rr) = ((r[5] >> 5 & 31) as u32, (r[5] & 31) as u32);
        let stage = self.slots[n].stage;
        let rate = self.rate(n, match stage { Stage::Attack => ar, Stage::Decay => d1, Stage::Sustain => d2, Stage::Release => rr });
        let mut by = 0;
        if rate > 1 {
            // Slow ones only move now and then; fast ones by more at a time.
            const STEPS: [u8; 4] = [0b1010_1010, 0b1011_1010, 0b1110_1110, 0b1111_1110];
            let shift = 12u32.saturating_sub(rate >> 2);
            if self.counter & ((1 << shift) - 1) == 0 {
                by = (STEPS[(rate & 3) as usize] >> (self.counter >> shift & 7) & 1) as u32;
                if rate >= 48 {
                    by = if rate >= 52 { (1 + by) << ((rate >> 2) - 13) } else { by };
                }
            }
        }
        let s = &mut self.slots[n];
        match stage {
            Stage::Attack => {
                if by > 0 {
                    s.level = s.level.saturating_sub((s.level * by >> 4) + 1);
                }
                if s.level == 0 && r[5] & 0x4000 == 0 {
                    s.stage = Stage::Decay;
                }
            }
            _ => {
                s.level = (s.level + by).min(SILENT);
                if stage == Stage::Decay && s.level >> 5 >= low {
                    s.stage = Stage::Sustain;
                }
                if stage == Stage::Release && s.level == SILENT {
                    s.on = false;
                }
            }
        }
    }

    /// One sample from one slot.
    #[inline(always)]
    fn slot(&mut self, n: usize) -> i32 {
        let r: [u16; 16] = self.regs[n * 16..n * 16 + 16].try_into().unwrap();
        // The LFO goes round 256 steps, each lasting some samples.
        let wait = LFO[(r[9] >> 10 & 31) as usize];
        if self.counter % wait == 0 {
            self.slots[n].lfo = (self.slots[n].lfo + 1) & 255;
        }
        let lfo = self.slots[n].lfo;
        let wave = |shape: u16, noise: u32| match shape { 0 => lfo, 1 => if lfo < 128 { 0 } else { 255 }, 2 => if lfo < 128 { lfo * 2 } else { 511 - lfo * 2 }, _ => noise & 255 };

        let pitch = r[8];
        let mut step = (0x400 | (pitch & 0x3FF) as u32) << (octave(pitch) + 8) as u32 >> 4;
        if r[9] >> 5 & 7 != 0 {
            let w = wave(r[9] >> 8 & 3, self.noise) as i32 - 128;
            step = (step as i32 + (step as i64 * w as i64 >> (16 - (r[9] >> 5 & 7))) as i32) as u32;
        }
        // Others may push it off where it would be.
        let mut push = 0;
        let depth = r[7] >> 12;
        if depth != 0 {
            let of = |k: u16| self.ring[(self.ring_at + (k & 63) as usize) & 63] as i32;
            push = (of(r[7] >> 6) + of(r[7])) << 10 >> (26 - depth as i32);
        }
        let s = &self.slots[n];
        let eight = r[0] & 0x10 != 0;
        let base = ((r[0] & 15) as u32) << 16 | r[1] as u32;
        let at = (s.phase >> 14) as i32 + (push >> 6);
        let get = |k: i32| -> i32 {
            let k = (k & 0xFFFF) as u32;
            if eight {
                let a = base + k;
                (self.ram[(a >> 1) as usize & 0x3_FFFF] >> (8 * (!a & 1))) as i8 as i32 * 256
            } else {
                self.ram[((base >> 1) + k) as usize & 0x3_FFFF] as i16 as i32
            }
        };
        let mut v = match r[0] >> 7 & 3 {
            0 => {
                let part = (s.phase >> 8 & 63) as i32;
                let (a, b) = (get(at), get(if s.back { at - 1 } else { at + 1 }));
                (a * (64 - part) + b * part) >> 6
            }
            1 => self.noise as i16 as i32,
            _ => 0,
        };
        if r[0] & 0x200 != 0 {
            v ^= 0x7FFF;
        }
        if r[0] & 0x400 != 0 {
            v = (v ^ 0x8000) as i16 as i32;
        }

        // On through the sound, and round its loop.
        let (from, end) = ((r[2] as u32) << 14, (r[3] as u32) << 14);
        let s = &mut self.slots[n];
        let kind = r[0] >> 5 & 3;
        if s.back { s.phase = s.phase.wrapping_sub(step) } else { s.phase = s.phase.wrapping_add(step) }
        if !s.looping && !s.back && s.phase >= from {
            s.looping = true;
            if r[5] & 0x4000 != 0 && s.stage == Stage::Attack {
                s.stage = Stage::Decay;
            }
            if kind == 2 {
                // Straight to the end, and backwards from there.
                s.back = true;
                s.phase = end.wrapping_sub(s.phase - from);
            }
        }
        if s.looping {
            let size = (end.wrapping_sub(from)).max(1 << 14);
            match kind {
                0 => if s.phase >= end { s.on = false; s.level = SILENT },
                1 => while s.phase >= end && end > from { s.phase -= size },
                2 => if s.phase < from || s.phase > end { s.phase = s.phase.wrapping_add(size).clamp(from, end) },
                _ if s.back => if s.phase < from || s.phase > end {
                    s.back = false;
                    s.phase = (from + from.wrapping_sub(s.phase)).clamp(from, end);
                },
                _ => if s.phase >= end {
                    s.back = true;
                    s.phase = end.wrapping_sub(s.phase - end).clamp(from, end);
                },
            }
        }

        // How loud.
        if r[6] & 0x100 == 0 {
            let mut quiet = (r[6] & 0xFF) as u32 * 4;
            if r[5] & 0x8000 == 0 {
                quiet += if s.stage == Stage::Attack && r[4] & 0x20 != 0 { 0 } else { s.level };
            }
            if r[9] & 7 != 0 {
                quiet += wave(r[9] >> 3 & 3, self.noise >> 3) * 2 >> (7 - (r[9] & 7));
            }
            v = v * self.volume[quiet.min(SILENT) as usize] as i32 >> 15;
        }
        self.slots[n].out = v as i16;
        v
    }

    /// Everything the slots do in one sample.
    fn sample(&mut self) -> [i16; 2] {
        self.counter = self.counter.wrapping_add(1);
        self.noise = self.noise >> 1 | ((self.noise ^ self.noise >> 5) & 1) << 16;
        let (mut left, mut right) = (0i32, 0i32);
        self.effects.mixs = [0; 16];
        let mut pan = |v: i32, send: u16, side: u16| {
            if send == 0 {
                return;
            }
            let v = v >> (7 - send);
            // Three decibels at a time, to one side or the other.
            let k = (side & 15) as i32;
            let less = if k == 15 { 0 } else { let h = v >> (k >> 1); if k & 1 != 0 { h * 181 >> 8 } else { h } };
            if side & 16 == 0 {
                left += less;
                right += v;
            } else {
                left += v;
                right += less;
            }
        };
        for n in 0..32 {
            let mut v = 0;
            if self.slots[n].on {
                self.envelope(n);
                v = self.slot(n);
                if self.muted >> n & 1 != 0 {
                    v = 0;
                }
                let mix = self.regs[n * 16 + 10];
                if mix & 7 != 0 {
                    let m = &mut self.effects.mixs[(mix >> 3 & 15) as usize];
                    *m += v << 4 >> (7 - (mix & 7));
                }
                let out = self.regs[n * 16 + 11];
                pan(v, out >> 13, out >> 8 & 31);
            } else {
                self.slots[n].out = 0;
            }
            // (The oldest goes: what's 64 back.)
            if self.regs[n * 16 + 6] & 0x200 == 0 {
                self.ring[self.ring_at] = v as i16;
            }
            self.ring_at = (self.ring_at + 1) & 63;
        }
        self.effects.mixs.iter_mut().for_each(|m| *m = (*m).clamp(-0x8_0000, 0x7_FFFF));
        if self.no_cd {
            self.effects.exts = [0; 2];
        }
        self.effects.run(&mut self.ram, self.common[1]);
        for n in 0..18 {
            let out = self.regs[n * 16 + 11];
            if out & 0xE0 != 0 {
                let v = if n < 16 { self.effects.efreg[n] } else { self.effects.exts[n - 16] } as i32;
                pan(v, out >> 5 & 7, out & 31);
            }
        }
        self.time();
        let master = (self.common[0] & 15) as i32;
        let all = |v: i32| {
            if master == 0 {
                return 0;
            }
            let k = 15 - master;
            let v = v >> (k >> 1);
            (if k & 1 != 0 { v * 181 >> 8 } else { v }).clamp(-32768, 32767) as i16
        };
        [all(left), all(right)]
    }

    fn time(&mut self) {
        for k in 0..3 {
            let slow = self.common[0x0C + k] >> 8 & 7;
            let (v, over) = self.timers[k].overflowing_add(256 >> slow);
            self.timers[k] = v;
            if over {
                self.ask_both(6 + k as u16);
            }
        }
        // (Every sample's asked for all the time: it's only worth saying if anyone's listening.)
        if (self.common[0x0F] | self.common[0x15]) & 0x400 != 0 {
            self.ask_both(10);
        }
    }
}

/// How many samples each step of the LFO lasts.
const LFO: [u32; 32] = [1013, 907, 749, 638, 507, 442, 383, 313, 253, 221, 187, 157, 124, 108, 92, 76, 60, 52, 44, 36, 28, 24, 20, 16, 12, 10, 8, 6, 4, 3, 2, 1];

fn octave(pitch: u16) -> i32 {
    ((pitch << 1) as i16 >> 12) as i32
}
fn half(r: &mut i32, a: u32, v: u16) {
    *r = ring_bits(if a & 2 == 0 { *r & !255 | (v & 255) as i32 } else { *r & 255 | (v as i32) << 8 }, 24);
}

impl Effects {
    /// 128 steps, each a multiply and an add, with a delay line in sound RAM. After the manual's drawing of it.
    fn run(&mut self, ram: &mut [u16], ring: u16) {
        self.efreg = [0; 16];
        if self.length == 0 {
            return;
        }
        let size = 0x2000u32 << (ring >> 7 & 3);
        let base = ((ring & 0x7F) as u32) << 12;
        let (mut acc, mut y_reg, mut frc, mut adrs, mut memory) = (0i32, 0i32, 0i32, 0u32, 0i32);
        for (n, i) in self.program.chunks_exact(4).enumerate().take(self.length) {
            let bit = |w: usize, b: u32| i[w] >> b & 1 != 0;
            let read = self.temp[((i[0] >> 8 & 127) as u32 + self.dec) as usize & 127];
            let ira = (i[1] >> 6 & 63) as usize;
            if bit(1, 5) {
                self.mems[(i[1] & 31) as usize] = memory;
            }
            let input = match ira { 0..=31 => self.mems[ira], 32..=47 => ring_bits(self.mixs[ira - 32] << 4, 24), 48 | 49 => (self.exts[ira - 48] as i32) << 8, _ => 0 };
            let mut b = if bit(2, 1) { 0 } else if bit(2, 0) { acc } else { read };
            if bit(2, 2) {
                b = -b;
            }
            let x = if bit(1, 15) { input } else { read };
            let y = match i[1] >> 13 & 3 { 0 => frc, 1 => self.coef[(i[3] >> 9 & 63) as usize] as i16 as i32 >> 3, 2 => y_reg >> 11 & 0x1FFF, _ => y_reg >> 4 & 0xFFF };
            if bit(2, 3) {
                y_reg = input;
            }
            let shift = i[2] >> 4 & 3;
            let shifted = match shift {
                0 => acc.clamp(-0x80_0000, 0x7F_FFFF),
                1 => (acc * 2).clamp(-0x80_0000, 0x7F_FFFF),
                2 => ring_bits(acc * 2, 24),
                _ => ring_bits(acc, 24),
            };
            acc = ring_bits((x as i64 * ring_bits(y, 13) as i64 >> 12) as i32 + b, 26);
            if bit(0, 7) {
                self.temp[((i[0] & 127) as u32 + self.dec) as usize & 127] = shifted;
            }
            if bit(2, 6) {
                frc = if shift == 3 { shifted & 0xFFF } else { shifted >> 11 & 0x1FFF };
            }
            let (write, fetch) = (bit(2, 14), bit(2, 13));
            // (Memory's only there for every other step.)
            if (write || fetch) && n & 1 != 0 {
                let table = bit(2, 15);
                let mut a = self.madrs[(i[3] >> 2 & 31) as usize] as u32;
                if !table { a += self.dec }
                if bit(3, 1) { a += adrs & 0xFFF }
                a += bit(3, 0) as u32;
                a = (if table { a & 0xFFFF } else { a & (size - 1) }) + base & 0x3_FFFF;
                let whole = bit(3, 15);
                if fetch {
                    memory = if whole { (ram[a as usize] as i16 as i32) << 8 } else { unpack(ram[a as usize]) };
                }
                if write {
                    ram[a as usize] = if whole { (shifted >> 8) as u16 } else { pack(shifted) };
                }
            }
            if bit(2, 7) {
                adrs = if shift == 3 { shifted >> 12 & 0xFFF } else { input >> 16 & 0xFFF } as u32;
            }
            if bit(2, 12) {
                let e = &mut self.efreg[(i[2] >> 8 & 15) as usize];
                *e = (*e as i32 + (shifted >> 8)).clamp(-32768, 32767) as i16;
            }
        }
        self.dec = self.dec.wrapping_sub(1) & 0xFFFF;
    }
}

/// The DSP keeps 24 bits in 16, as a sign, a power and a number.
fn unpack(v: u16) -> i32 {
    let (sign, mut power, number) = ((v >> 15) as i32, (v >> 11 & 15) as i32, (v & 0x7FF) as i32);
    let mut u = number << 11;
    if power > 11 {
        power = 11;
        u |= sign << 22;
    } else {
        u |= (sign ^ 1) << 22;
    }
    ring_bits(u | sign << 23, 24) >> power
}
fn pack(v: i32) -> u16 {
    let sign = v >> 23 & 1;
    let mut t = (v ^ v << 1) & 0xFF_FFFF;
    let mut power = 0;
    while power < 12 && t & 0x80_0000 == 0 {
        t <<= 1;
        power += 1;
    }
    let number = if power < 12 { (v << power & 0x3F_FFFF) >> 11 } else { v & 0x7FF };
    (number as u16 & 0x7FF) | (sign as u16) << 15 | (power as u16) << 11
}

/// The 68000's side of it: sound RAM, and the registers from 100000 on.
impl m68k::Bus for Chip {
    fn read8(&mut self, a: u32) -> u8 {
        (self.read16(a & !1) >> (8 * (!a & 1))) as u8
    }
    fn read16(&mut self, a: u32) -> u16 {
        self.clocks += 4;
        match a >> 20 & 15 {
            0 => self.ram[(a >> 1) as usize & 0x3_FFFF],
            1 => self.read(a & 0xFFE),
            _ => 0,
        }
    }
    fn write8(&mut self, a: u32, v: u8) {
        self.clocks += 4;
        let (v, mask) = (v as u16 * 0x101, 0xFFu16 << (8 * (!a & 1)));
        match a >> 20 & 15 {
            0 => { let w = &mut self.ram[(a >> 1) as usize & 0x3_FFFF]; *w = *w & !mask | v & mask }
            1 => self.write(a & 0xFFE, v, mask),
            _ => {}
        }
    }
    fn write16(&mut self, a: u32, v: u16) {
        self.clocks += 4;
        match a >> 20 & 15 {
            0 => self.ram[(a >> 1) as usize & 0x3_FFFF] = v,
            1 => self.write(a & 0xFFE, v, 0xFFFF),
            _ => {}
        }
    }
    fn fetch(&mut self, a: u32, timed: bool) -> u16 {
        self.clocks += 4 * timed as i32;
        if a >> 20 & 15 == 0 { self.ram[(a >> 1) as usize & 0x3_FFFF] } else { 0 }
    }
    fn idle(&mut self, clocks: u32) {
        self.clocks += clocks as i32;
    }
    fn ipl(&self) -> u8 {
        self.level
    }
}

impl Scsp {
    pub fn new() -> Scsp {
        Scsp { cpu: Cpu::new(), chip: Chip::new(), running: false, out: vec![], samples: 0 }
    }
    /// Everything but what's in the memory.
    pub fn reset(&mut self) {
        let ram = std::mem::take(&mut self.chip.ram);
        let (muted, no_cd) = (self.chip.muted, self.chip.no_cd);
        self.chip = Chip { ram, muted, no_cd, ..Chip::new() };
        self.running = false;
    }
    /// Starts the 68000 from what's at the bottom of its memory, or stops it.
    pub fn power(&mut self, on: bool) {
        self.running = on;
        if on {
            self.cpu.reset(&mut self.chip);
        }
    }

    /// One sample: the 68000's share of it, then the slots'. `cd` is what's coming from the disc.
    pub fn run(&mut self, cd: [i16; 2]) {
        while self.running && self.chip.clocks < CLOCKS && !self.cpu.halted {
            if self.cpu.stopped && self.chip.level == 0 {
                self.chip.clocks = CLOCKS;
                break;
            }
            self.cpu.step(&mut self.chip);
        }
        self.finish(cd);
    }
    /// One instruction of the 68000's; and the slots, if that's the end of a sample.
    pub fn step(&mut self, cd: impl FnOnce() -> [i16; 2]) -> bool {
        if self.running && self.chip.clocks < CLOCKS && !self.cpu.halted {
            self.cpu.step(&mut self.chip);
        }
        if !self.running || self.cpu.halted || self.chip.clocks >= CLOCKS {
            self.finish(cd());
            return true;
        }
        false
    }
    fn finish(&mut self, cd: [i16; 2]) {
        self.chip.clocks = if self.running { self.chip.clocks - CLOCKS } else { 0 };
        self.chip.effects.exts = cd;
        let v = self.chip.sample();
        self.out.push(v);
        self.samples += 1;
    }
}
impl Sync for Scsp {
    fn sync(&mut self, s: &mut State) {
        self.cpu.sync(s);
        self.chip.sync(s);
        self.running.sync(s);
        self.samples.sync(s);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn play(s: &mut Scsp, n: usize) -> Vec<i32> {
        s.out.clear();
        (0..n).for_each(|_| s.run([0; 2]));
        s.out.iter().map(|v| v[0] as i32).collect()
    }
    /// A slot that loops a wave of 64 samples from the start of memory.
    fn tone(s: &mut Scsp, n: u32, more: &[(u32, u16)]) {
        for i in 0..64 {
            s.chip.ram[i] = ((i as f64 * std::f64::consts::TAU / 64.0).sin() * 16000.0) as i16 as u16;
        }
        s.chip.write(0x400, 0xF, 0xFFFF);
        for (r, v) in [(2, 0), (4, 0), (6, 64), (8, 31), (10, 31), (12, 0), (16, 0), (22, 0xE000)].iter().chain(more) {
            s.chip.write(n * 32 + r, *v, 0xFFFF);
        }
        s.chip.write(n * 32, 0x1820, 0xFFFF);
    }

    #[test]
    fn pitch() {
        // Up an octave, and half as long: how often it goes up through nothing says.
        for (r, times) in [(0x0000, 100), (0x0800, 200), (0x7800, 50), (0x0200, 150)] {
            let mut s = Scsp::new();
            tone(&mut s, 3, &[(16, r)]);
            let v = play(&mut s, 6400);
            let ups = v.windows(2).filter(|w| w[0] < 0 && w[1] >= 0).count() as i32;
            assert!((ups - times).abs() <= 1, "{r:X}: {ups}, not {times}");
            assert!(*v.iter().max().unwrap() > 15000);
        }
    }

    #[test]
    fn envelopes() {
        // Down to halfway at one speed, then let go at another.
        let mut s = Scsp::new();
        tone(&mut s, 0, &[(8, 20 << 6 | 31), (10, 8 << 5 | 22)]);
        play(&mut s, 200);
        assert_eq!(s.chip.slots[0].stage, Stage::Decay);
        play(&mut s, 40_000);
        assert_eq!((s.chip.slots[0].stage, s.chip.slots[0].level), (Stage::Sustain, 256));
        s.chip.write(0, 0x1020, 0xFFFF);
        assert_eq!(s.chip.slots[0].stage, Stage::Release);
        play(&mut s, 40_000);
        assert!(!s.chip.slots[0].on);
        // The manual has the slowest of these taking 3.6 milliseconds, and one 48 slower ones 118 seconds, for all of it.
        for (rate, ms) in [(62, 3.6), (48, 43.0), (32, 690.0)] {
            let mut s = Scsp::new();
            tone(&mut s, 0, &[(8, (rate / 2) << 6 | 31), (10, 31 << 5), (16, 0x7800)]);
            let mut n = 0;
            while s.chip.slots[0].level < 31 << 5 && n < 100_000 {
                s.run([0; 2]);
                n += 1;
            }
            let got = n as f64 / 44.1;
            assert!((got / ms - 1.0).abs() < 0.25, "{rate}: {got} ms, not {ms}");
        }
    }

    #[test]
    fn sides_and_slots() {
        let mut s = Scsp::new();
        tone(&mut s, 0, &[(22, 0xEF00)]);
        (0..64).for_each(|_| s.run([0; 2]));
        assert!(s.out.iter().all(|v| v[0] == 0) && s.out.iter().any(|v| v[1] > 10_000));
        // One pushes another about: it's the same note, but not the same shape.
        let mut s = Scsp::new();
        tone(&mut s, 0, &[(22, 0)]);
        tone(&mut s, 1, &[]);
        let plain = play(&mut s, 640);
        s.chip.write(32 + 14, 0xB << 12 | 63 << 6 | 63, 0xFFFF);
        let bent = play(&mut s, 640);
        assert!(plain != bent && bent[..64].iter().zip(&bent[64..128]).all(|(a, b)| (a - b).abs() < 600));
        // Silenced, the rest of the machine never knows.
        s.chip.muted = 2;
        assert!(play(&mut s, 640).iter().all(|v| *v == 0));
    }

    #[test]
    fn effects() {
        for v in [0, 1, -1, 0x7F_FFFF, -0x80_0000, 0x1234, -0x54321, 0x3FFF] {
            let back = unpack(pack(v));
            assert!((back - v).abs() <= (v.abs() >> 10).max(1), "{v} came back as {back}");
        }
        // What's put in comes out of EFREG 0 half as loud, 100 samples later, through the delay line.
        let mut s = Scsp::new();
        s.chip.write(0x400, 0xF, 0xFFFF);
        s.chip.write(0x700, 0x7FF8, 0xFFFF);
        s.chip.write(0x702, 0x4000, 0xFFFF);
        s.chip.write(0x780, 0, 0xFFFF);
        s.chip.write(0x782, 100, 0xFFFF);
        s.chip.write(22, 0xE0, 0xFFFF);
        let steps: [[u16; 4]; 7] = [
            [0, 1 << 15 | 1 << 13 | 0x30 << 6, 2, 0],       // the input times the first number
            [0, 0, 1 << 14 | 1 << 5 | 1 << 4 | 2, 1 << 15], // written
            [0, 0, 2, 0],
            [0, 0, 1 << 13 | 2, 1 << 15 | 1 << 2],          // read, from further on
            [0, 1 << 5 | 1, 2, 0],                          // kept
            [0, 1 << 15 | 1 << 13 | 1 << 6, 2, 1 << 9],     // halved
            [0, 0, 1 << 12 | 2, 0],
        ];
        for (n, w) in steps.iter().flatten().enumerate() {
            s.chip.write(0x800 + n as u32 * 2, *w, 0xFFFF);
        }
        s.run([10_000, 0]);
        let v = play(&mut s, 200);
        let at = v.iter().position(|v| v.abs() > 1000).expect("nothing came out");
        assert!((98..=100).contains(&at) && (v[at] - 5000).abs() < 50, "{at}: {}", v[at]);
    }

    #[test]
    fn the_68000_runs_it() {
        // It sets timer A going, and adds one to 1000 every time that interrupts.
        let mut s = Scsp::new();
        let mut put = |a: usize, w: &[u16]| s.chip.ram[a / 2..a / 2 + w.len()].copy_from_slice(w);
        put(0, &[0, 0x8000, 0, 0x400]);
        put(0x68, &[0, 0x500]); // level 2
        put(0x400, &[
            0x33FC, 0x0040, 0x0010, 0x041E, // move.w #$40,$10041e: timer A's allowed
            0x33FC, 0x0040, 0x0010, 0x0426, // level 2
            0x33FC, 0x00F0, 0x0010, 0x0418, // sixteen samples
            0x4E72, 0x2000, 0x60FA, // stop #$2000; bra
        ]);
        put(0x500, &[
            0x5278, 0x1000, // addq.w #1,$1000
            0x33FC, 0x00F0, 0x0010, 0x0418, //
            0x33FC, 0x0040, 0x0010, 0x0422, // cleared
            0x4E73,
        ]);
        s.power(true);
        play(&mut s, 1610);
        assert!((95..=101).contains(&s.chip.ram[0x800]), "{}", s.chip.ram[0x800]);
    }
}
