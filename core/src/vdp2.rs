//! VDP2, which shows: up to four flat screens, two that turn, VDP1's frame
//! buffer, and what's behind them all, put together by priority a line at a
//! time, so that anything changed on the way down the screen shows.
//!
//! A dot on its way is 32 bits: its colour (red in the bottom byte), then bit
//! 25 for whether it's to be mixed with what's under it, which screen it's
//! from, and in the top three its priority. Nothing there at all is 0.

use crate::state::{State, Sync, words};
use crate::vdp1::Vdp1;

pub const WIDEST: usize = 704;
pub const TALLEST: usize = 512;
const MIX: u32 = 1 << 25;
const RGB: u32 = 0xFF_FFFF;

/// The screens, as their numbers are in a dot. RBG1 has NBG0's place, and its settings.
pub const BACK: usize = 0;
pub const NBG0: usize = 1;
pub const RBG0: usize = 5;
pub const SPRITE: usize = 6;
pub const LAYERS: [&str; 7] = ["Sprites", "RBG0", "NBG0", "NBG1", "NBG2", "NBG3", "RBG1"];

type Dots = [u32; WIDEST];

pub struct Vdp2 {
    pub vram: Vec<u16>,
    pub cram: Vec<u16>,
    pub regs: Vec<u16>,
    /// The palette as colours of 24 bits, and the top bit of each in bit 24.
    palette: Vec<u32>,
    pub pal: bool,
    /// How far each zoomed screen's got down, in 256ths, since it began or its line table was last read.
    down: [i32; 2],
    /// The turning screens' tables, read at the top and as they say.
    turn: [Turn; 2],
    /// Which half of an interlaced picture this is.
    pub odd: bool,
    pub latched: [u16; 2],
    pub latch_seen: bool,
    /// The picture: as wide and tall as it says.
    pub picture: Vec<u32>,
    pub width: usize,
    pub height: usize,
    /// Screens not to be shown, for a debugger: in the order they're listed.
    pub hidden: u8,
    line: Option<Box<Line>>,
}
impl Sync for Vdp2 {
    fn sync(&mut self, s: &mut State) {
        words(s, &mut self.vram);
        words(s, &mut self.cram);
        words(s, &mut self.regs);
        self.pal.sync(s);
        self.down.sync(s);
        self.turn.sync(s);
        self.odd.sync(s);
        self.latched.sync(s);
        self.latch_seen.sync(s);
        // (An interlaced picture's other half has to come from somewhere.)
        self.width.sync(s);
        self.height.sync(s);
        self.width = self.width.min(WIDEST);
        self.height = self.height.min(TALLEST);
        if s.loading() {
            self.palette();
        }
    }
}

struct Line {
    sprite: Dots,
    layers: [Dots; 6],
    top: Dots,
    under: Dots,
    third: Dots,
    /// The ratio each sprite dot mixes at, and the priority of a shadow there.
    ratio: [u8; WIDEST],
    shadow: [u8; WIDEST],
    sprite_window: [bool; WIDEST],
    windows: [[bool; WIDEST]; 2],
    mask: [bool; WIDEST],
    /// What a turning screen's coefficients say the line colour is.
    tint: [u8; WIDEST],
}

/// One turning screen's numbers, with 16 bits after the point.
#[derive(Default, Clone, Copy)]
struct Turn {
    start: [i64; 3],
    start_by: [i64; 2],
    by: [i64; 2],
    m: [i64; 6],
    p: [i64; 3],
    c: [i64; 3],
    move_by: [i64; 2],
    k: [i64; 2],
    ka: i64,
    ka_line: i64,
    ka_dot: i64,
}
impl Sync for Turn {
    fn sync(&mut self, s: &mut State) {
        self.start.sync(s);
        self.start_by.sync(s);
        self.by.sync(s);
        self.m.sync(s);
        self.p.sync(s);
        self.c.sync(s);
        self.move_by.sync(s);
        self.k.sync(s);
        self.ka.sync(s);
        self.ka_line.sync(s);
        self.ka_dot.sync(s);
    }
}

/// How one screen's dots are found and what's made of them.
struct Screen {
    /// Which it is, in a dot.
    id: usize,
    priority: u8,
    /// 0 to 4: 16, 256 or 2048 colours, or 15 or 24 bits.
    depth: u16,
    bitmap: Option<(u32, u32, u32)>,
    bitmap_palette: u16,
    bitmap_flags: u16,
    big: bool,
    pattern: u16,
    /// Where each plane is, how many there are across, and how many pages each is, across and down.
    planes: [u32; 16],
    across: u32,
    plane: (u32, u32),
    /// Added to every colour.
    offset: u16,
    /// Nought's a colour like any other.
    solid: bool,
    mixes: bool,
    special_priority: u16,
    special_mix: u16,
    codes: u8,
}

fn mul(a: i64, b: i64) -> i64 {
    a * b >> 16
}

impl Vdp2 {
    pub fn new(pal: bool) -> Vdp2 {
        let line = Line {
            sprite: [0; WIDEST], layers: [[0; WIDEST]; 6], top: [0; WIDEST], under: [0; WIDEST], third: [0; WIDEST], ratio: [0; WIDEST], shadow: [0; WIDEST], sprite_window: [false; WIDEST], windows: [[false; WIDEST]; 2], mask: [false; WIDEST], tint: [0; WIDEST],
        };
        Vdp2 {
            vram: vec![0; 0x4_0000], cram: vec![0; 0x800], regs: vec![0; 0x90], palette: vec![0; 0x800], pal, down: [0; 2], turn: Default::default(), odd: true, latched: [0; 2], latch_seen: false, picture: vec![0xFF00_0000; WIDEST * TALLEST],
            width: 320, height: 224, hidden: 0, line: Some(Box::new(line)),
        }
    }
    pub fn reset(&mut self) {
        self.regs.fill(0);
        self.palette();
    }

    /// A register, by its address in the manual.
    #[inline(always)]
    pub fn r(&self, a: usize) -> u16 {
        self.regs[a >> 1]
    }

    // MARK: Colours

    pub fn write_colour(&mut self, a: usize, v: u16) {
        let i = a >> 1 & 0x7FF;
        self.cram[i] = v;
        match self.r(0xE) >> 12 & 3 {
            0 => {
                self.cram[i ^ 0x400] = v;
                self.palette[i] = spread(v);
                self.palette[i ^ 0x400] = spread(v);
            }
            1 => self.palette[i] = spread(v),
            _ => self.long_colour(i),
        }
    }
    fn long_colour(&mut self, i: usize) {
        let v = (self.cram[i & !1] as u32) << 16 | self.cram[i | 1] as u32;
        self.palette[i >> 1 & 0x3FF] = v & RGB | v >> 31 << 24;
        self.palette[i >> 1 & 0x3FF | 0x400] = v & RGB | v >> 31 << 24;
    }
    fn palette(&mut self) {
        if self.r(0xE) >> 12 & 3 >= 2 {
            (0..0x800).step_by(2).for_each(|i| self.long_colour(i));
        } else {
            (0..0x800).for_each(|i| self.palette[i] = spread(self.cram[i]));
        }
    }
    pub fn colour(&self, i: usize) -> u32 {
        self.palette[i & 0x7FF]
    }

    pub fn write(&mut self, a: usize, v: u16) {
        self.regs[a >> 1] = v;
        if a == 0xE {
            self.palette();
        }
    }

    // MARK: The shape of the picture

    pub fn dots(&self) -> usize {
        [320, 352, 640, 704][(self.r(0) & 3) as usize]
    }
    pub fn wide(&self) -> bool {
        self.r(0) & 2 != 0
    }
    pub fn lines(&self) -> usize {
        match self.r(0) >> 4 & 3 { 0 => 224, 1 => 240, _ if self.pal => 256, _ => 240 }
    }
    /// Every other line each time, making a picture that's twice as tall.
    pub fn double(&self) -> bool {
        self.r(0) >> 6 & 3 == 3
    }
    pub fn interlaced(&self) -> bool {
        self.r(0) & 0x80 != 0
    }
    pub fn on(&self) -> bool {
        self.r(0) & 0x8000 != 0
    }

    #[inline(always)]
    fn word(&self, a: u32) -> u16 {
        self.vram[(a >> 1) as usize & 0x3_FFFF]
    }
    #[inline(always)]
    fn long(&self, a: u32) -> u32 {
        (self.word(a) as u32) << 16 | self.word(a + 2) as u32
    }

    /// The top of the picture.
    pub fn frame(&mut self) {
        self.odd = !self.interlaced() || !self.odd;
        self.down = [0; 2];
        let (w, h) = (self.dots(), self.lines() << self.double() as u32);
        if (w, h) != (self.width, self.height) {
            (self.width, self.height) = (w, h);
            self.picture.fill(0xFF00_0000);
        }
        for i in 0..2 {
            self.read_turn(i, true);
        }
    }

    fn read_turn(&mut self, i: usize, all: bool) {
        let base = ((self.r(0xBC) as u32 & 7) << 16 | self.r(0xBE) as u32) << 1 & 0x7_FF7C | (i as u32) << 7;
        let l = |o: u32, bits: u32| {
            // Those many bits, with their sign, and only the ten after the point that there are.
            ((self.long(base + o) << (32 - bits)) as i32 >> (32 - bits)) as i64 & !0x3F
        };
        let w = |o: u32| ((self.word(base + o) << 2) as i16 >> 2) as i64 * 65536;
        let control = self.r(0xB2) >> (i * 8);
        let mut t = self.turn[i];
        if all || control & 1 != 0 {
            t.start[0] = l(0, 29);
        }
        if all || control & 2 != 0 {
            t.start[1] = l(4, 29);
        }
        if all || control & 4 != 0 {
            t.ka = (self.long(base + 0x54) & !0x3F) as i64;
        }
        if all {
            t.start[2] = l(8, 29);
            t.start_by = [l(0xC, 19), l(0x10, 19)];
            t.by = [l(0x14, 19), l(0x18, 19)];
            t.m = [0x1C, 0x20, 0x24, 0x28, 0x2C, 0x30].map(|o| l(o, 20));
            t.p = [w(0x34), w(0x36), w(0x38)];
            t.c = [w(0x3C), w(0x3E), w(0x40)];
            t.move_by = [l(0x44, 30), l(0x48, 30)];
            t.k = [0x4C, 0x50].map(|o| ((self.long(base + o) << 8) as i32 >> 8) as i64);
            t.ka_line = l(0x58, 26);
            t.ka_dot = l(0x5C, 26);
        }
        self.turn[i] = t;
    }

    // MARK: Lines

    /// Shows a line, from what's in every register and memory now.
    pub fn draw(&mut self, y: usize, v1: &Vdp1) {
        if let Some(mut line) = self.line.take() {
            self.compose(y, v1, &mut line);
            self.line = Some(line);
        }
        // Ready for the next.
        for i in 0..2 {
            self.down[i] += self.zoom(i).1;
            if y + 1 < self.lines() {
                let t = &mut self.turn[i];
                t.start[0] += t.start_by[0];
                t.start[1] += t.start_by[1];
                t.ka += t.ka_line;
                self.read_turn(i, false);
            }
        }
    }

    fn zoom(&self, i: usize) -> (i32, i32) {
        let z = |a: usize| (self.r(a + i * 16) as i32 & 7) << 8 | (self.r(a + 2 + i * 16) >> 8) as i32;
        (z(0x78), z(0x7C))
    }

    fn compose(&mut self, y: usize, v1: &Vdp1, l: &mut Line) {
        let w = self.width.min(self.dots());
        let double = self.double();
        // Where in the picture this is, and in a screen that has twice as many lines.
        let row = if double { y * 2 + self.odd as usize } else { y };
        if row >= self.height {
            return;
        }
        let back = {
            let a = ((self.r(0xAC) as u32 & 7) << 16 | self.r(0xAE) as u32) << 1;
            spread(self.word(a + if self.r(0xAC) & 0x8000 != 0 { y as u32 * 2 } else { 0 })) & RGB
        };
        if !self.on() {
            let c = if self.r(0) & 0x100 != 0 { back } else { 0 };
            self.picture[row * WIDEST..row * WIDEST + w].fill(c | 0xFF00_0000);
            return;
        }
        self.sprites(y, w, v1, l);
        self.windows(row, w, l);

        // Which screens there are.
        let on = self.r(0x20);
        let hidden = self.hidden;
        let shown = |bit: usize| hidden >> bit & 1 == 0;
        let turning = on & 0x20 != 0;
        l.top[..w].fill(back);
        l.under[..w].fill(back);
        l.third[..w].fill(back);
        if shown(0) {
            let sprite = l.sprite;
            let masked = self.window_mask(self.r(0xD4) >> 8, w, l);
            self.lay(w, &sprite, masked, l);
        }
        for i in [5usize, 0, 1, 2, 3] {
            let enabled = if i == 5 { on & 0x10 != 0 && shown(1) } else if i == 0 && turning { shown(6) } else { on >> i & 1 != 0 && !(turning) && shown(2 + i) };
            if !enabled {
                continue;
            }
            // (There are only so many turns to go round for the screens' reads: more colours in one leave no room for others.)
            let n0 = self.r(0x28) >> 4 & 7;
            let n1 = self.r(0x28) >> 12 & 3;
            if !turning && (i == 1 && on & 1 != 0 && n0 == 4 || i == 2 && on & 1 != 0 && n0 >= 2 || i == 3 && (on & 1 != 0 && n0 == 4 || on & 2 != 0 && n1 >= 2)) {
                continue;
            }
            let s = self.screen(i, turning);
            if s.priority == 0 {
                continue;
            }
            let mut dots = std::mem::replace(&mut l.layers[i], [0; WIDEST]);
            if i == 5 || i == 0 && turning {
                self.turned(i, w, &s, l, &mut dots);
            } else {
                self.flat(i, y, row, w, &s, &mut dots);
            }
            if self.r(0x22) >> (if i == 5 { 4 } else { i }) & 1 != 0 {
                let by = (self.r(0x22) >> 8 & 15) as usize + 1;
                (0..w).for_each(|x| dots[x] = dots[x - x % by]);
            }
            let control = match i { 0 => self.r(0xD0), 1 => self.r(0xD0) >> 8, 2 => self.r(0xD2), 3 => self.r(0xD2) >> 8, _ => self.r(0xD4) };
            let mask = self.window_mask(control, w, l);
            self.lay(w, &dots, mask, l);
            l.layers[i] = dots;
        }
        self.finish(y, row, w, l);
    }

    /// Puts a screen's dots with the others': the nearer goes on top, and the first there if they're as near.
    fn lay(&self, w: usize, dots: &Dots, masked: bool, l: &mut Line) {
        let (top, under, third) = (&mut l.top[..w], &mut l.under[..w], &mut l.third[..w]);
        let mask = &l.mask[..w];
        for x in 0..w {
            let d = dots[x];
            if d == 0 || masked && mask[x] {
                continue;
            }
            if d >> 29 > top[x] >> 29 {
                third[x] = under[x];
                under[x] = top[x];
                top[x] = d;
            } else if d >> 29 > under[x] >> 29 {
                third[x] = under[x];
                under[x] = d;
            } else if d >> 29 > third[x] >> 29 {
                third[x] = d;
            }
        }
    }

    // MARK: Windows

    fn windows(&self, row: usize, w: usize, l: &mut Line) {
        let used = self.r(0xD0) | self.r(0xD2) | self.r(0xD4) | self.r(0xD6);
        for i in 0..2 {
            if used & 0x0202 << (i * 2) == 0 {
                continue;
            }
            let b = 0xC0 + i * 8;
            let table = self.r(0xD8 + i * 4);
            let inside = row >= (self.r(b + 2) & 0x1FF) as usize && row <= (self.r(b + 6) & 0x1FF) as usize;
            let (mut x0, mut x1) = (self.r(b) & 0x3FF, self.r(b + 4) & 0x3FF);
            if table & 0x8000 != 0 {
                let a = ((table as u32 & 7) << 16 | self.r(0xDA + i * 4) as u32) << 1;
                let v = self.long(a + (row >> self.double() as u32) as u32 * 4);
                (x0, x1) = ((v >> 16) as u16, v as u16);
                if x1 & 0x8000 != 0 {
                    // (Nothing at all.)
                    (x0, x1) = (1, 0);
                }
                (x0, x1) = (x0 & 0x3FF, x1 & 0x3FF);
            }
            let shift = !self.wide() as u16;
            let (x0, x1) = ((x0 >> shift) as usize, (x1 >> shift) as usize);
            let line = &mut l.windows[i];
            line[..w].fill(false);
            if inside && x0 <= x1 && x0 < w {
                line[x0..=x1.min(w - 1)].fill(true);
            }
        }
    }
    /// Works out where a screen's hidden by its windows. False if it hasn't any.
    fn window_mask(&self, control: u16, w: usize, l: &mut Line) -> bool {
        if control & 0x2A == 0 {
            return false;
        }
        let all = control & 0x80 != 0;
        let mask = &mut l.mask[..w];
        mask.fill(all);
        for (i, from) in [&l.windows[0], &l.windows[1], &l.sprite_window].into_iter().enumerate() {
            let c = control >> (i * 2);
            if c & 2 != 0 {
                let outside = c & 1 != 0;
                if all { mask.iter_mut().zip(from).for_each(|(m, f)| *m &= *f != outside) } else { mask.iter_mut().zip(from).for_each(|(m, f)| *m |= *f != outside) }
            }
        }
        true
    }

    // MARK: Sprites

    fn sprites(&self, y: usize, w: usize, v1: &Vdp1, l: &mut Line) {
        let control = self.r(0xE0);
        let kind = control & 15;
        let mixed = control & 0x20 != 0;
        let window = control & 0x10 != 0;
        let bytes = v1.regs[crate::vdp1::TVMR] & 1 != 0;
        let turned = v1.regs[crate::vdp1::TVMR] & 2 != 0;
        let frame = &v1.frames[v1.drawing ^ 1];
        let priorities: [u32; 8] = std::array::from_fn(|i| (self.r(0xF0 + (i & 6)) >> (8 * (i & 1)) & 7) as u32);
        let ratios: [u8; 8] = std::array::from_fn(|i| (self.r(0x100 + (i & 6)) >> (8 * (i & 1)) & 31) as u8);
        // Where the priority and the ratio are in each type, how many bits of colour there are, and whether it's a shadow at the top.
        const TYPES: [(u16, u16, u16, u16, u32, bool); 16] = [
            (14, 3, 11, 7, 11, false), (13, 7, 11, 3, 11, false), (14, 1, 11, 7, 11, true), (13, 3, 11, 3, 11, true), (13, 3, 10, 7, 10, true), (12, 7, 11, 1, 11, true), (12, 7, 10, 3, 10, true), (12, 7, 9, 7, 9, true),
            (7, 1, 0, 0, 7, false), (7, 1, 6, 1, 6, false), (6, 3, 0, 0, 6, false), (0, 0, 6, 3, 6, false), (7, 1, 0, 0, 8, false), (7, 1, 6, 1, 8, false), (6, 3, 0, 0, 8, false), (0, 0, 6, 3, 8, false),
        ];
        let (ps, pm, cs, cm, bits, top) = TYPES[kind as usize];
        let colours = (1u16 << bits) - 1;
        let shadow = colours - 1;
        let offset = (self.r(0xE6) >> 4 & 7) << 8;
        let mixes = self.r(0xEC) & 0x40 != 0;
        let (how, against) = (control >> 12 & 3, (control >> 8 & 7) as u32);
        let id = (SPRITE as u32) << 26;
        l.sprite_window[..w].fill(false);
        l.shadow[..w].fill(0);
        // How many dots of the picture each of its is.
        let stretch = self.wide() && !bytes;
        let t = &self.turn[0];
        for x in 0..w {
            l.sprite[x] = 0;
            let fx = if stretch { x >> 1 } else { x };
            let v = if turned {
                // The frame buffer itself is turned, the way RBG0 is.
                let h = fx as i64;
                let (a, b) = (t.start[0] + t.by[0] * h, t.start[1] + t.by[1] * h);
                let (a, b) = (a >> 16, b >> 16);
                if a < 0 || b < 0 || a >= 512 || b >= if bytes { 512 } else { 256 } { 0 } else if bytes { frame[(b as usize) << 8 | a as usize >> 1] >> (8 * (!a & 1)) & 255 } else { frame[(b as usize) << 9 | a as usize] }
            } else if bytes {
                let at = (y & 255) << 10 | fx & 1023;
                frame[at >> 1] >> (8 * (!at & 1)) & 255
            } else {
                frame[(y & 255) << 9 | fx & 511]
            };
            if v == 0 {
                continue;
            }
            if mixed && v & 0x8000 != 0 && !bytes {
                let p = priorities[0];
                if p != 0 {
                    let mix = mixes && match how { 0 => p <= against, 1 => p == against, 2 => p >= against, _ => true };
                    l.sprite[x] = p << 29 | id | (mix as u32) << 25 | spread(v) & RGB;
                    l.ratio[x] = ratios[0];
                }
                continue;
            }
            let p = priorities[(v >> ps & pm) as usize];
            let ratio = ratios[(v >> cs & cm) as usize];
            let c = v & colours;
            if c == shadow {
                l.shadow[x] = p as u8;
                continue;
            }
            if top && v & 0x8000 != 0 {
                if window {
                    l.sprite_window[x] = true;
                    if c == 0 {
                        continue;
                    }
                } else {
                    // A shadow over whatever's there; and over itself, if it's a colour as well.
                    l.shadow[x] = p as u8;
                    if v & 0x7FFF == 0 {
                        continue;
                    }
                }
            }
            let c = self.palette[((c + offset) & 0x7FF) as usize];
            let mix = mixes && match how { 0 => p <= against, 1 => p == against, 2 => p >= against, _ => c >> 24 != 0 };
            if p != 0 {
                l.sprite[x] = p << 29 | id | (mix as u32) << 25 | c & RGB;
                l.ratio[x] = ratio;
            }
        }
    }

    // MARK: Flat screens

    /// Everything about a screen that doesn't change along a line: 0 to 3 are NBG0 to 3 and 5's RBG0. With `turning`, 0 is RBG1.
    fn screen(&self, i: usize, turning: bool) -> Screen {
        let (ca, cb) = (self.r(0x28), self.r(0x2A));
        let (big, bitmap, size, depth) = match i {
            0 => (ca & 1, ca & 2 != 0, ca >> 2 & 3, ca >> 4 & 7),
            1 => (ca >> 8 & 1, ca & 0x200 != 0, ca >> 10 & 3, ca >> 12 & 3),
            2 => (cb & 1, false, 0, cb >> 1 & 1),
            3 => (cb >> 4 & 1, false, 0, cb >> 5 & 1),
            _ => (cb >> 8 & 1, cb & 0x200 != 0, cb >> 10 & 1, cb >> 12 & 7),
        };
        let turns = i == 5 || turning;
        let bank = match i { 5 => self.r(0x3E) & 7, 0 if turning => self.r(0x3E) >> 4 & 7, _ => self.r(0x3C) >> (i * 4) & 7 } as u32;
        let pattern = self.r(if i == 5 { 0x38 } else { 0x30 + i * 2 });
        let plane = match i { 5 => self.r(0x3A) >> 8, 0 if turning => self.r(0x3A) >> 12, _ => self.r(0x3A) >> (i * 2) } & 3;
        let plane = (if plane & 1 != 0 { 2 } else { 1 }, if plane == 3 { 2 } else { 1 });
        let page = (if pattern & 0x8000 != 0 { 2 } else { 4 }) * if big != 0 { 32 * 32 } else { 64 * 64 };
        let map = |k: usize| {
            let at = match i { 5 => 0x50 + k, 0 if turning => 0x60 + k, _ => 0x40 + i * 4 + k };
            let n = bank << 6 | (self.r(at & !1) >> (8 * (at & 1)) & 63) as u32;
            (n & !(plane.0 * plane.1 - 1)) * page
        };
        let across = if turns { 4 } else { 2 };
        let place = if i == 5 { 4 } else { i };
        let offset = match i { 5 => self.r(0xE6) & 7, _ => self.r(0xE4) >> (i * 4) & 7 } << 8;
        let numbers = match i { 5 => self.r(0x2E), 1 => self.r(0x2C) >> 8, _ => self.r(0x2C) };
        Screen {
            id: if i == 5 { RBG0 } else { NBG0 + i },
            priority: match i { 5 => self.r(0xFC), 0 => self.r(0xF8), 1 => self.r(0xF8) >> 8, 2 => self.r(0xFA), _ => self.r(0xFA) >> 8 } as u8 & 7,
            depth,
            bitmap: bitmap.then_some((bank << 17, 512 << (size >> 1 & (i != 5) as u16), 256 << (size & 1))),
            bitmap_palette: (numbers & 7) << 4,
            bitmap_flags: (numbers >> 5 & 1) << 1 | numbers >> 4 & 1,
            big: big != 0,
            pattern,
            planes: std::array::from_fn(|k| if k < across * across { map(k) } else { 0 }),
            across: across as u32,
            plane,
            offset,
            solid: self.r(0x20) >> (8 + place) & 1 != 0,
            mixes: self.r(0xEC) >> place & 1 != 0,
            special_priority: self.r(0xEA) >> (place * 2) & 3,
            special_mix: self.r(0xEE) >> (place * 2) & 3,
            codes: if self.r(0x24) >> place & 1 != 0 { (self.r(0x26) >> 8) as u8 } else { self.r(0x26) as u8 },
        }
    }

    /// What's in a pattern name: the character, its palette, whether it's turned over, and its two special bits (priority, then mixing).
    #[inline(always)]
    fn pattern(&self, s: &Screen, x: u32, y: u32) -> (u32, u16, bool, bool, u16) {
        // Which plane it's in, which page of that, and where in that.
        let (pw, ph) = (9 + s.plane.0.trailing_zeros(), 9 + s.plane.1.trailing_zeros());
        let plane = s.planes[((y >> ph) % s.across * s.across + (x >> pw) % s.across) as usize & 15];
        let page = (y >> 9 & (s.plane.1 - 1)) * s.plane.0 + (x >> 9 & (s.plane.0 - 1));
        let shift = 3 + s.big as u32;
        let n = (y & 511) >> shift << (9 - shift) | (x & 511) >> shift;
        let cells = 1 << (2 * (9 - shift));
        let a = plane + (page * cells + n) * if s.pattern & 0x8000 != 0 { 2 } else { 4 };
        self.decode(s, if s.pattern & 0x8000 != 0 { self.word(a) as u32 } else { self.long(a) })
    }
    #[inline(always)]
    fn decode(&self, s: &Screen, v: u32) -> (u32, u16, bool, bool, u16) {
        let p = s.pattern as u32;
        if p & 0x8000 == 0 {
            return (v & 0x7FFF, (v >> 16 & 0x7F) as u16, v >> 30 & 1 != 0, v >> 31 != 0, (v >> 28 & 3) as u16);
        }
        let extra = p & 31;
        let palette = if s.depth == 0 { (p >> 5 & 7) << 4 | v >> 12 } else { v >> 8 & 0x70 } as u16;
        let flags = (p >> 8 & 3) as u16;
        let small = p & 0x4000 == 0;
        let number = match (small, s.big) {
            (true, false) => extra << 10 | v & 0x3FF,
            (true, true) => (extra & 0x1C) << 10 | (v & 0x3FF) << 2 | extra & 3,
            (false, false) => (extra & 0x1C) << 10 | v & 0xFFF,
            (false, true) => (extra & 0x10) << 10 | (v & 0xFFF) << 2 | extra & 3,
        };
        (number, palette, small && v & 0x400 != 0, small && v & 0x800 != 0, flags)
    }

    /// A dot of colour that's come out of memory, made ready to be compared with others.
    #[inline(always)]
    fn dot(&self, s: &Screen, code: u32, palette: u16, flags: u16) -> u32 {
        let (clear, c) = match s.depth {
            0 => (code == 0, self.palette[(s.offset + (palette << 4) + code as u16) as usize & 0x7FF]),
            1 => (code == 0, self.palette[(s.offset + ((palette & 0x70) << 4) + code as u16) as usize & 0x7FF]),
            2 => (code & 0x7FF == 0, self.palette[(s.offset + (code as u16 & 0x7FF)) as usize & 0x7FF]),
            3 => (code & 0x8000 == 0, spread(code as u16)),
            _ => (code >> 31 == 0, code & RGB | code >> 31 << 24),
        };
        if clear && !s.solid {
            return 0;
        }
        let marked = s.depth < 3 && s.codes >> (code >> 1 & 7) & 1 != 0;
        let priority = match s.special_priority {
            0 => s.priority,
            1 => s.priority & 6 | (flags >> 1) as u8,
            _ => s.priority & 6 | (flags & 2 != 0 && marked) as u8,
        };
        let mixes = s.mixes && match s.special_mix { 0 => true, 1 => flags & 1 != 0, 2 => flags & 1 != 0 && marked, _ => c >> 24 != 0 };
        if priority == 0 { 0 } else { (priority as u32) << 29 | (s.id as u32) << 26 | (mixes as u32) << 25 | c & RGB }
    }
    /// The colour a dot has in a character or a bitmap, from where its first is.
    #[inline(always)]
    fn code(&self, depth: u16, base: u32, n: u32) -> u32 {
        match depth {
            0 => (self.word(base + n / 2) >> (4 * (!n & 3)) & 15) as u32,
            1 => (self.word(base + n) >> (8 * (!n & 1)) & 255) as u32,
            2 | 3 => self.word(base + n * 2) as u32,
            _ => self.long(base + n * 4),
        }
    }
    #[inline(always)]
    fn at(&self, s: &Screen, x: u32, y: u32) -> u32 {
        if let Some((base, w, h)) = s.bitmap {
            let c = self.code(s.depth, base, (y & (h - 1)) * w + (x & (w - 1)));
            return self.dot(s, c, s.bitmap_palette, s.bitmap_flags);
        }
        let (n, palette, fx, fy, flags) = self.pattern(s, x, y);
        self.in_character(s, n, palette, fx, fy, flags, x, y)
    }
    #[inline(always)]
    fn in_character(&self, s: &Screen, n: u32, palette: u16, fx: bool, fy: bool, flags: u16, x: u32, y: u32) -> u32 {
        let size = if s.big { 15 } else { 7 };
        let (x, y) = (if fx { !x } else { x } & size, if fy { !y } else { y } & size);
        // Cells are 32 bytes for each four bits a dot takes; the four in a big one follow each other.
        let cell = (y >> 3) << 1 | x >> 3;
        let bytes = [32, 64, 128, 128, 256][s.depth.min(4) as usize];
        self.dot(s, self.code(s.depth, n * 32 + cell * bytes, (y & 7) << 3 | x & 7), palette, flags)
    }

    fn flat(&mut self, i: usize, y: usize, row: usize, w: usize, s: &Screen, dots: &mut Dots) {
        let blocks = if self.r(0x22) >> i & 1 != 0 { (self.r(0x22) >> 12) as usize + 1 } else { 1 };
        let mosaic = |v: usize| v - v % blocks;
        let double = self.double();
        let (mut sx, mut sy): (i64, i64);
        let mut by = 0x100;
        let mut columns = None;
        if i < 2 {
            let b = 0x70 + i * 16;
            let part = |a: usize| (self.r(a) as i64 & 0x7FF) << 8 | (self.r(a + 2) >> 8) as i64;
            sx = part(b);
            sy = part(b + 4);
            by = self.zoom(i).0 as i64;
            let control = self.r(0x9A) >> (i * 8);
            let has = (control >> 1 & 7) as u32;
            if has != 0 {
                let a = ((self.r(0xA0 + i * 4) as u32 & 7) << 16 | self.r(0xA2 + i * 4) as u32) << 1;
                let every = control >> 4 & 3;
                let step = y >> every;
                let a = a + step as u32 * has.count_ones() * 4;
                let table = [self.long(a), self.long(a + 4), self.long(a + 8)];
                let mut a = 0;
                let mut next = || { a += 1; table[a - 1] as i64 };
                if has & 1 != 0 {
                    sx += next() >> 8 & 0x7_FFFF;
                }
                if has & 2 != 0 {
                    // (It's from the table, and not from how far down it is.)
                    let v = next() >> 8 & 0x7_FFFF;
                    if y & ((1 << every) - 1) == 0 {
                        self.down[i] = 0;
                    }
                    sy += v;
                }
                if has & 4 != 0 {
                    by = next() >> 8 & 0x7FF;
                }
            }
            sy += if double { 2 * self.down[i] as i64 + if self.odd { self.zoom(i).1 as i64 } else { 0 } } else { self.down[i] as i64 };
            if self.r(0x22) >> i & 1 != 0 && has & 2 == 0 {
                sy -= (row - mosaic(row)) as i64 * self.zoom(i).1 as i64;
            }
            if control & 1 != 0 {
                // One for every eight dots, in turn with the other screen's if that has them too.
                let both = self.r(0x9A) & 0x101 == 0x101;
                let a = ((self.r(0x9C) as u32 & 7) << 16 | self.r(0x9E) as u32) << 1;
                columns = Some((a + if both { i as u32 * 4 } else { 0 }, if both { 8 } else { 4 }));
            }
        } else {
            let b = 0x90 + (i - 2) * 4;
            sx = ((self.r(b) & 0x7FF) as i64) << 8;
            sy = ((self.r(b + 2) & 0x7FF) as i64 + mosaic(row) as i64) << 8;
        }
        let yy = (sy >> 8) as u32;
        if by == 0x100 && columns.is_none() {
            // Straight across, a character at a time.
            let x0 = (sx >> 8) as u32;
            if let Some((base, bw, bh)) = s.bitmap {
                let first = (yy & (bh - 1)) * bw;
                for (x, d) in dots[..w].iter_mut().enumerate() {
                    *d = self.dot(s, self.code(s.depth, base, first + (x0 + x as u32 & (bw - 1))), s.bitmap_palette, s.bitmap_flags);
                }
                return;
            }
            let size = if s.big { 16 } else { 8 };
            let mut x = 0;
            while x < w {
                let px = x0 + x as u32;
                let n = ((size - (px & (size - 1))) as usize).min(w - x);
                let (c, palette, fx, fy, flags) = self.pattern(s, px, yy);
                for k in 0..n {
                    dots[x + k] = self.in_character(s, c, palette, fx, fy, flags, px + k as u32, yy);
                }
                x += n;
            }
            return;
        }
        let mut at = sx;
        let mut yy = yy;
        for (x, d) in dots[..w].iter_mut().enumerate() {
            if let Some((a, step)) = columns {
                let past = x as u32 + (sx >> 8 & 7) as u32;
                if x == 0 || past & 7 == 0 {
                    let k = past >> 3;
                    let v = (self.long(a + k * step) >> 8 & 0x7_FFFF) as i64;
                    yy = ((sy + v) >> 8) as u32;
                }
            }
            *d = self.at(s, (at >> 8) as u32, yy);
            at += by;
        }
    }

    // MARK: Turning screens

    fn turned(&self, i: usize, w: usize, s: &Screen, l: &mut Line, dots: &mut Dots) {
        // RBG1 only ever uses the second set of numbers.
        let mode = if i == 0 { 1 } else { self.r(0xB0) & 3 };
        let window = mode == 3 && self.window_mask(self.r(0xD6), w, l);
        let wide = self.wide();
        let other = if i == 5 && mode >= 2 {
            // The second set has planes of its own.
            let mut o = self.screen(5, false);
            let bank = (self.r(0x3E) >> 4 & 7) as u32;
            let plane = self.r(0x3A) >> 12 & 3;
            o.plane = (if plane & 1 != 0 { 2 } else { 1 }, if plane == 3 { 2 } else { 1 });
            let page = (if s.pattern & 0x8000 != 0 { 2 } else { 4 }) * if s.big { 32 * 32 } else { 64 * 64 };
            o.planes = std::array::from_fn(|k| ((bank << 6 | (self.r(0x60 + (k & !1)) >> (8 * (k & 1)) & 63) as u32) & !(o.plane.0 * o.plane.1 - 1)) * page);
            if let Some(b) = &mut o.bitmap {
                b.0 = bank << 17;
            }
            Some(o)
        } else if i == 5 && mode == 1 {
            // (With only the second set, those are the planes too.)
            let mut o = self.screen(5, false);
            let r1 = self.screen(0, true);
            let page = (if s.pattern & 0x8000 != 0 { 2 } else { 4 }) * if s.big { 32 * 32 } else { 64 * 64 };
            let bank = (self.r(0x3E) >> 4 & 7) as u32;
            o.plane = r1.plane;
            o.planes = std::array::from_fn(|k| ((bank << 6 | (self.r(0x60 + (k & !1)) >> (8 * (k & 1)) & 63) as u32) & !(o.plane.0 * o.plane.1 - 1)) * page);
            if let Some(b) = &mut o.bitmap {
                b.0 = bank << 17;
            }
            Some(o)
        } else {
            None
        };
        let line = [self.along(0), self.along(1)];
        let coloured = self.r(0xB4) & 0x1010 != 0;
        if coloured && i == 5 {
            l.tint[..w].fill(0x80);
        }
        let n = if wide { w / 2 } else { w };
        let get = |x: usize, which: usize, tint: &mut u8| -> Option<u32> {
            let a = &line[which];
            let screen = if which == 1 { other.as_ref().unwrap_or(s) } else { s };
            let (mut kx, mut ky, mut xp) = (a.k[0], a.k[1], a.origin[0]);
            if a.control & 1 != 0 {
                let c = self.coefficient(a, x);
                if a.control & 16 != 0 {
                    *tint = (c >> 24 & 0x7F) as u8;
                }
                if c >> 31 != 0 {
                    return None;
                }
                let v = ((c << 8) as i32 >> 8) as i64;
                match a.control >> 2 & 3 { 0 => (kx, ky) = (v, v), 1 => kx = v, 2 => ky = v, _ => xp = v << 8 }
            }
            let h = x as i64;
            let px = (mul(kx, a.from[0] + a.by[0] * h) + xp) >> 16;
            let py = (mul(ky, a.from[1] + a.by[1] * h) + a.origin[1]) >> 16;
            // What there is past the edges.
            let (fw, fh) = match screen.bitmap { Some((_, w, h)) => (w as i64, h as i64), None => ((2048 * screen.plane.0) as i64, (2048 * screen.plane.1) as i64) };
            let over = self.r(0x3A) >> (if which == 1 { 14 } else { 10 }) & 3;
            let outside = px < 0 || py < 0 || px >= fw || py >= fh;
            if over == 3 && (px < 0 || py < 0 || px >= 512 || py >= 512) || over == 2 && outside {
                return Some(0);
            }
            if over == 1 && outside && screen.bitmap.is_none() {
                let v = self.r(0xB8 + which * 2) as u32;
                let (n, palette, fx, fy, flags) = self.decode(&Screen { pattern: screen.pattern | 0x8000, ..*screen }, v);
                return Some(self.in_character(screen, n, palette, fx, fy, flags, px as u32, py as u32));
            }
            Some(self.at(screen, px as u32, py as u32))
        };
        for x in 0..n {
            let mut tint = 0x80;
            let d = match mode {
                0 => get(x, 0, &mut tint),
                1 => get(x, 1, &mut tint),
                2 => get(x, 0, &mut tint).or_else(|| get(x, 1, &mut tint)),
                _ => get(x, (window && l.mask[if wide { x * 2 } else { x }]) as usize, &mut tint),
            }.unwrap_or(0);
            if wide {
                (dots[x * 2], dots[x * 2 + 1]) = (d, d);
            } else {
                dots[x] = d;
            }
            if coloured && i == 5 {
                if wide { (l.tint[x * 2], l.tint[x * 2 + 1]) = (tint, tint) } else { l.tint[x] = tint }
            }
        }
    }

    /// What one set of numbers comes to for this line.
    fn along(&self, i: usize) -> Along {
        let t = &self.turn[i];
        let m = &t.m;
        let d = [t.start[0] - t.p[0], t.start[1] - t.p[1], t.start[2] - t.p[2]];
        let e = [t.p[0] - t.c[0], t.p[1] - t.c[1], t.p[2] - t.c[2]];
        let by = |k: usize, v: &[i64; 3]| mul(m[k], v[0]) + mul(m[k + 1], v[1]) + mul(m[k + 2], v[2]);
        let control = self.r(0xB4) >> (i * 8) & 31;
        Along {
            from: [by(0, &d), by(3, &d)],
            by: [mul(m[0], t.by[0]) + mul(m[1], t.by[1]), mul(m[3], t.by[0]) + mul(m[4], t.by[1])],
            origin: [by(0, &e) + t.c[0] + t.move_by[0], by(3, &e) + t.c[1] + t.move_by[1]],
            k: t.k,
            control,
            table: (self.r(0xB6) as u32 >> (i * 8) & 7) << 16,
            ka: t.ka,
            ka_dot: t.ka_dot,
        }
    }
    /// A coefficient, as a long is: whether it's clear, a line colour, and a number with 16 bits after the point.
    #[inline(always)]
    fn coefficient(&self, a: &Along, x: usize) -> u32 {
        let n = (a.table).wrapping_add(((a.ka + a.ka_dot * x as i64) >> 16) as u32);
        let from_colours = self.r(0xE) & 0x8000 != 0;
        if a.control & 2 == 0 {
            if from_colours {
                let i = 0x400 | (n as usize & 0x1FF) << 1;
                return (self.cram[i] as u32) << 16 | self.cram[i | 1] as u32;
            }
            return self.long((n & 0x1_FFFF) << 2);
        }
        let v = if from_colours { self.cram[0x400 | n as usize & 0x3FF] } else { self.word((n & 0x3_FFFF) << 1) } as u32;
        (v >> 15) << 31 | ((v << 17) as i32 >> 11) as u32 & RGB
    }

    // MARK: Putting it together

    fn finish(&mut self, y: usize, row: usize, w: usize, l: &mut Line) {
        let mixing = self.r(0xEC);
        let line_colour = {
            let a = ((self.r(0xA8) as u32 & 7) << 16 | self.r(0xAA) as u32) << 1;
            self.word(a + if self.r(0xA8) & 0x8000 != 0 { y as u32 * 2 } else { 0 }) as usize & 0x7FF
        };
        let lined = self.r(0xE8);
        // By the number each screen has in a dot.
        let place = |id: usize| match id { BACK => 5, SPRITE => 6, RBG0 => 4, id => id - 1 };
        let has_line: [bool; 8] = std::array::from_fn(|id| id != 7 && id != BACK && lined >> [0, 0, 1, 2, 3, 4, 5, 0][id] & 1 != 0);
        let ratios: [u8; 8] = [
            self.r(0x10E) >> 8, self.r(0x108), self.r(0x108) >> 8, self.r(0x10A), self.r(0x10A) >> 8, self.r(0x10C), 0, self.r(0x10E),
        ].map(|v| v as u8 & 31);
        // (Each screen's got one of two amounts to have added, or neither.)
        let amount = |b: usize| [0, 2, 4].map(|o| ((self.r(b + o) << 7) as i16 >> 7) as i32);
        let amounts = [amount(0x114), amount(0x11A)];
        let offsets: [Option<[i32; 3]>; 8] = std::array::from_fn(|id| if id == 7 { None } else { (self.r(0x110) >> place(id) & 1 != 0).then(|| amounts[(self.r(0x112) >> place(id) & 1) as usize]) });
        let any_offset = offsets.iter().any(|o| o.is_some_and(|o| o != [0; 3]));
        let shaded = self.r(0xE2);
        let can_shade: [bool; 8] = std::array::from_fn(|id| id != 7 && (id == SPRITE || shaded >> place(id) & 1 != 0));
        let windowed = self.window_mask(self.r(0xD6) >> 8, w, l);
        let any_shadow = l.shadow[..w].iter().any(|s| *s != 0);
        let tinted = self.r(0xB4) & 0x1010 != 0;
        let extended = mixing & 0x400 != 0 && !self.wide();
        let out = &mut self.picture[row * WIDEST..row * WIDEST + w];
        for x in 0..w {
            let t = l.top[x];
            let id = (t >> 26 & 7) as usize;
            let mut c = t & RGB;
            if t & MIX != 0 && !(windowed && l.mask[x]) {
                // With the line's own colour, if it's got one; or whatever's under it.
                let (mut under, mut under_id) = (l.under[x], (l.under[x] >> 26 & 7) as usize);
                if extended && under & MIX != 0 && !has_line[id] {
                    under = under & !RGB | halves(under & RGB, l.third[x] & RGB);
                }
                if has_line[id] {
                    let mut n = line_colour;
                    if tinted && id == RBG0 && l.tint[x] & 0x80 == 0 {
                        n = n & 0x780 | l.tint[x] as usize;
                    }
                    let c = self.palette[n] & RGB;
                    under = if extended && mixing & 0x20 != 0 { halves(c, under & RGB) } else { c };
                    under_id = 7;
                }
                let under = under & RGB;
                c = if mixing & 0x100 != 0 {
                    add(c, under)
                } else {
                    let of = if mixing & 0x200 != 0 { under_id } else { id };
                    let r = if of == SPRITE { l.ratio[x] } else { ratios[of] } as u32;
                    // (Red and blue at once, then green.)
                    let (a, b) = (31 - r, r + 1);
                    ((c & 0xFF00FF) * a + (under & 0xFF00FF) * b) >> 5 & 0xFF00FF | ((c & 0xFF00) * a + (under & 0xFF00) * b) >> 5 & 0xFF00
                };
            }
            if any_offset {
                if let Some(o) = &offsets[id] {
                    let k = |s: u32, o: i32| ((c >> s & 255) as i32 + o).clamp(0, 255) as u32;
                    c = k(0, o[0]) | k(8, o[1]) << 8 | k(16, o[2]) << 16;
                }
            }
            if any_shadow && l.shadow[x] != 0 && l.shadow[x] as u32 >= t >> 29 && can_shade[id] {
                c = c >> 1 & 0x7F7F7F;
            }
            out[x] = c | 0xFF00_0000;
        }
    }

    // MARK: For a debugger

    /// Where everything a screen needs is: a line or two about it.
    pub fn describe(&self, i: usize) -> Option<(String, u8)> {
        let on = self.r(0x20);
        let turning = on & 0x20 != 0;
        let (n, turning) = match i { 1 => (5, false), 6 => (0, true), i => (i - 2, turning) };
        if !(if i == 1 { on & 0x10 != 0 } else if i == 6 { turning && on & 0x20 != 0 } else { !turning && on >> n & 1 != 0 }) {
            return None;
        }
        let s = self.screen(n, turning);
        let colours = ["16 colours", "256 colours", "2048 colours", "32,768 colours", "16 million colours"][s.depth.min(4) as usize];
        Some((
            match s.bitmap {
                Some((base, w, h)) => format!("a bitmap of {w} by {h} at 0x{base:05X}, {colours}"),
                None => format!("{} cells, {colours}, planes of {} by {} at 0x{:05X}", if s.big { "2 by 2" } else { "1 by 1" }, s.plane.0, s.plane.1, s.planes[0]),
            },
            s.priority,
        ))
    }
    /// All of a flat or turning screen, whether or not it's shown: how wide and tall, and its dots.
    pub fn whole(&self, i: usize, most: u32) -> (u32, u32, Vec<u32>) {
        let (n, turning) = match i { 1 => (5, false), 6 => (0, true), i => (i - 2, false) };
        let mut s = self.screen(n, turning);
        s.priority = s.priority.max(1);
        s.special_priority = 0;
        let (w, h) = match s.bitmap { Some((_, w, h)) => (w, h), None => (512 * s.across * s.plane.0, 512 * s.across * s.plane.1) };
        let (w, h) = (w.min(most), h.min(most));
        (w, h, (0..w * h).map(|k| { let d = self.at(&s, k % w, k / w); if d == 0 { 0 } else { d & RGB | 0xFF00_0000 } }).collect())
    }
    /// Characters as they are in memory, from an address, a row of so many at a time.
    pub fn characters(&self, base: u32, depth: u16, palette: usize, across: usize, down: usize) -> Vec<u32> {
        let bytes = [32, 64, 128, 128, 256][depth.min(4) as usize];
        let wide = across * 8;
        (0..wide * down * 8).map(|k| {
            let (x, y) = (k % wide, k / wide);
            let n = (y / 8 * across + x / 8) as u32;
            let c = self.code(depth, base + n * bytes, ((y & 7) << 3 | x & 7) as u32);
            (match depth { 0 | 1 => self.palette[(palette + c as usize) & 0x7FF], 2 => self.palette[c as usize & 0x7FF], 3 => spread(c as u16), _ => c }) & RGB | 0xFF00_0000
        }).collect()
    }
}

struct Along {
    from: [i64; 2],
    by: [i64; 2],
    origin: [i64; 2],
    k: [i64; 2],
    control: u16,
    table: u32,
    ka: i64,
    ka_dot: i64,
}

/// 15 bits of colour as 24, with the top bit in bit 24.
#[inline(always)]
pub fn spread(v: u16) -> u32 {
    let v = v as u32;
    (v & 31) << 3 | (v >> 5 & 31) << 11 | (v >> 10 & 31) << 19 | (v >> 15) << 24
}
fn halves(a: u32, b: u32) -> u32 {
    (a & b) + ((a ^ b) >> 1 & 0x7F7F7F)
}
fn add(a: u32, b: u32) -> u32 {
    let k = |s: u32| ((a >> s & 255) + (b >> s & 255)).min(255) << s;
    k(0) | k(8) | k(16)
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: u16 = 0x801F;
    const GREEN: u16 = 0x83E0;
    const BLUE: u16 = 0xFC00;

    /// Colours 1 to 3 red, green and blue; the back's 0x8421; character 1 all colour 1, 2 all colour 2, and 3 has 1 to 8 across it.
    fn rig() -> (Vdp2, Vdp1) {
        let mut v = Vdp2::new(false);
        for (i, c) in [(1, RED), (2, GREEN), (3, BLUE), (4, 0x9084), (0x11, BLUE)] {
            v.write_colour(i * 2, c);
        }
        for i in 0..16 {
            v.vram[16 + i] = 0x1111;
            v.vram[32 + i] = 0x2222;
            v.vram[48 + i] = if i & 1 == 0 { 0x1234 } else { 0x5678 };
        }
        // The back's colour from the end of the memory.
        v.vram[0x3_FFFF] = 0x8421;
        for (a, x) in [(0, 0x8000), (0xE, 0x1000), (0xAC, 3), (0xAE, 0xFFFF), (0x78, 1), (0x7C, 1), (0x88, 1), (0x8C, 1), (0xE0, 0x20)] {
            v.write(a, x);
        }
        (v, Vdp1::new())
    }
    /// NBG0 with one-word names from 0x10000, NBG1's from 0x20000: both at priority 2 and 3.
    fn screens(v: &mut Vdp2, on: u16) {
        for (a, x) in [(0x20, on), (0x30, 0x8000), (0x32, 0x8000), (0x40, 0x0808), (0x42, 0x0808), (0x44, 0x1010), (0x46, 0x1010), (0xF8, 0x0302)] {
            v.write(a, x);
        }
    }
    fn line(v: &mut Vdp2, y: usize, v1: &Vdp1) -> Vec<u32> {
        v.frame();
        (0..=y).for_each(|y| v.draw(y, v1));
        v.picture[y * WIDEST..][..v.width].iter().map(|c| c & RGB).collect()
    }
    fn rgb(c: u16) -> u32 {
        spread(c) & RGB
    }

    #[test]
    fn cells_and_scrolling() {
        let (mut v, d) = rig();
        assert_eq!(line(&mut v, 0, &d)[..2], [rgb(0x8421); 2]);
        screens(&mut v, 1);
        // Character 3, then it again the other way round, then 1.
        (v.vram[0x8000], v.vram[0x8001], v.vram[0x8002]) = (3, 0x403, 1);
        let l = line(&mut v, 0, &d);
        assert_eq!((v.width, v.height, l.len()), (320, 224, 320));
        assert_eq!([l[0], l[1], l[2], l[3], l[15], l[14], l[16], l[24]], [RED, GREEN, BLUE, 0x9084, RED, GREEN, RED, 0x8421].map(rgb));
        // Two dots along, and a line down the last of the first row of cells.
        v.write(0x70, 2);
        v.write(0x74, 1);
        (v.vram[50], v.vram[51]) = (0x2222, 0x2222);
        assert_eq!(line(&mut v, 0, &d)[..2], [rgb(GREEN); 2]);
        v.write(0x74, 0);
        assert_eq!(line(&mut v, 0, &d)[..2], [BLUE, 0x9084].map(rgb));
        // Twice as big.
        v.write(0x70, 0);
        (0x78..0x80).step_by(2).for_each(|a| v.write(a, 0));
        v.write(0x7A, 0x8000);
        v.write(0x7C, 1);
        assert_eq!(line(&mut v, 0, &d)[..4], [RED, RED, GREEN, GREEN].map(rgb));
    }

    #[test]
    fn priorities_mixing_and_offsets() {
        let (mut v, d) = rig();
        screens(&mut v, 3);
        (v.vram[0x8000], v.vram[0x1_0000], v.vram[0x8001]) = (1, 2, 1);
        assert_eq!([0, 8].map(|x| line(&mut v, 0, &d)[x]), [GREEN, RED].map(rgb));
        v.write(0xF8, 0x0203);
        assert_eq!(line(&mut v, 0, &d)[0], rgb(RED));
        // Half of each, and then both whole.
        v.write(0xEC, 1);
        v.write(0x108, 15);
        let c = line(&mut v, 0, &d)[0];
        assert!((c & 255).abs_diff(rgb(RED) / 2) < 5 && (c >> 8 & 255).abs_diff(rgb(GREEN) >> 9) < 5, "{c:06X}");
        v.write(0xEC, 0x101);
        assert_eq!(line(&mut v, 0, &d)[0], rgb(RED) | rgb(GREEN));
        // Less red.
        v.write(0xEC, 0);
        v.write(0x110, 1);
        v.write(0x114, 0x1F0);
        assert_eq!(line(&mut v, 0, &d)[0], rgb(RED) - 16);
        v.write(0x114, 0xFF);
        assert_eq!(line(&mut v, 0, &d)[8], 255);
    }

    #[test]
    fn windows() {
        let (mut v, d) = rig();
        screens(&mut v, 1);
        (0..40).for_each(|i| v.vram[0x8000 + i] = 1);
        // From 10 to 19 across, on lines 0 to 3: not inside it, then only inside it.
        for (a, x) in [(0xC0, 20), (0xC2, 0), (0xC4, 38), (0xC6, 3)] {
            v.write(a, x);
        }
        let shown = |v: &mut Vdp2, y| line(v, y, &d).iter().enumerate().filter(|c| *c.1 == rgb(RED)).map(|c| c.0).collect::<Vec<_>>();
        v.write(0xD0, 2);
        let a = shown(&mut v, 0);
        v.write(0xD0, 3);
        let b = shown(&mut v, 0);
        let (inside, outside) = if a.len() == 10 { (a, b) } else { (b, a) };
        assert_eq!(inside, (10..20).collect::<Vec<_>>());
        assert_eq!(outside, (0..10).chain(20..320).collect::<Vec<_>>());
    }

    #[test]
    fn turning() {
        let (mut v, d) = rig();
        // RBG0: a 512 by 256 bitmap of 256 colours, whose dots say how far across they are, for the first four.
        let put = |v: &mut Vdp2, a: usize, x: u32| (v.vram[a / 2], v.vram[a / 2 + 1]) = ((x >> 16) as u16, x as u16);
        for (a, x) in [(0x20, 0x10), (0x2A, 0x1200), (0x3E, 0), (0xFC, 4), (0xB0, 0), (0xBC, 1), (0xBE, 0)] {
            v.write(a, x);
        }
        v.vram[..0x1_0000].fill(0);
        (v.vram[0], v.vram[1], v.vram[256]) = (0x0102, 0x0300, 0x0300);
        // The table that turns it, at 0x20000: no turn at all.
        let t = 0x2_0000;
        let one = 0x1_0000;
        for (o, x) in [(0x10, one), (0x14, 0), (0x0C, 0), (0x1C, one), (0x2C, one), (0x54, one), (0x58, one)] {
            put(&mut v, t + o, x);
        }
        // Rows of what's multiplied: A B C, D E F.
        for o in (0..0x60).step_by(4) {
            put(&mut v, t + o, 0);
        }
        for (o, x) in [(0x0C, 0), (0x10, one), (0x14, one), (0x18, 0), (0x1C, one), (0x2C, one), (0x4C, one), (0x50, one)] {
            put(&mut v, t + o, x);
        }
        let l = line(&mut v, 0, &d);
        assert_eq!(l[..4], [RED, GREEN, BLUE, 0x8421].map(rgb), "{:?}", v.describe(1));
        assert_eq!(line(&mut v, 1, &d)[0], rgb(BLUE));
        // Twice as big across: each goes half as far.
        put(&mut v, t + 0x4C, one / 2);
        assert_eq!(line(&mut v, 0, &d)[..4], [RED, RED, GREEN, GREEN].map(rgb));
    }
}
