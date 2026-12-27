//! VDP1, which draws: a list of commands in its memory makes sprites,
//! polygons and lines in one frame buffer while the other's shown.
//!
//! Each command's drawn all at once, at the time it starts, and the next
//! starts when it would have finished.

use crate::state::{State, Sync, words};

pub const TVMR: usize = 0;
pub const FBCR: usize = 1;
pub const PTMR: usize = 2;
pub const EWDR: usize = 3;
pub const EWLR: usize = 4;
pub const EWRR: usize = 5;
pub const EDSR: usize = 8;
pub const LOPR: usize = 9;
pub const COPR: usize = 10;
pub const MODR: usize = 11;

pub struct Vdp1 {
    pub vram: Vec<u16>,
    /// The two frame buffers, and which is being drawn in.
    pub frames: [Vec<u16>; 2],
    pub drawing: usize,
    pub regs: [u16; 12],
    pub system: [i32; 2],
    /// Left, top, right and bottom.
    pub user: [i32; 4],
    pub local: [i32; 2],
    pub active: bool,
    /// Where the next command is, where to come back to, and when it starts.
    pub at: u32,
    back: Option<u32>,
    pub due: u64,
    /// What a write to FBCR has asked for at the next frame.
    asked: bool,
    erase: bool,
    /// Commands drawn, and pixels, since it was last asked.
    pub commands: u32,
    pub pixels: u64,
    /// For a debugger: draw nothing for commands like these.
    pub hidden: bool,
}
impl Sync for Vdp1 {
    fn sync(&mut self, s: &mut State) {
        words(s, &mut self.vram);
        words(s, &mut self.frames[0]);
        words(s, &mut self.frames[1]);
        self.drawing.sync(s);
        self.drawing &= 1;
        self.regs.sync(s);
        self.system.sync(s);
        self.user.sync(s);
        self.local.sync(s);
        self.active.sync(s);
        self.at.sync(s);
        self.back.sync(s);
        self.due.sync(s);
        self.asked.sync(s);
        self.erase.sync(s);
        self.commands.sync(s);
        self.pixels.sync(s);
    }
}

#[derive(Clone, Copy, Default, Debug)]
struct Point {
    x: i32,
    y: i32,
}

/// One command's worth of how to draw.
struct Style {
    pmod: u16,
    colour: u16,
    source: u32,
    width: i32,
    textured: bool,
    /// Lines overlap by a pixel, so there are no holes between them.
    fill: bool,
    /// What's outside this never gets drawn.
    clip: [i32; 4],
    user: Option<bool>,
    bytes: bool,
    big: bool,
}

/// Steps from one value to another over so many pixels.
#[derive(Clone, Copy)]
struct Step {
    v: i32,
    by: i32,
}
impl Step {
    fn new(a: i32, b: i32, n: i32) -> Step {
        // (To the middle of each.)
        Step { v: (a << 16) + 0x8000, by: if n > 0 { ((b - a) << 16) / n } else { 0 } }
    }
    fn get(&self) -> i32 {
        self.v >> 16
    }
    fn next(&mut self) {
        self.v += self.by;
    }
}

/// Three colours, 5 bits each, moving from one to another.
#[derive(Clone, Copy)]
struct Shade([Step; 3]);
impl Shade {
    fn new(a: u16, b: u16, n: i32) -> Shade {
        Shade([0, 5, 10].map(|s| Step::new((a >> s & 31) as i32, (b >> s & 31) as i32, n)))
    }
    fn get(&self) -> u16 {
        (0..3).fold(0, |v, i| v | (self.0[i].get().clamp(0, 31) as u16) << (i * 5))
    }
    fn next(&mut self) {
        self.0.iter_mut().for_each(Step::next);
    }
    /// A colour with the shade added: 16 leaves it as it is.
    #[inline(always)]
    fn add(&self, c: u16) -> u16 {
        let k = |i: usize| ((c >> (i * 5) & 31) as i32 + self.0[i].get() - 16).clamp(0, 31) as u16;
        c & 0x8000 | k(0) | k(1) << 5 | k(2) << 10
    }
}

fn signed(v: u16) -> i32 {
    ((v << 3) as i16 >> 3) as i32
}

impl Vdp1 {
    pub fn new() -> Vdp1 {
        Vdp1 {
            vram: vec![0; 0x4_0000], frames: [vec![0; 0x2_0000], vec![0; 0x2_0000]], drawing: 0, regs: [0; 12], system: [0; 2], user: [0; 4], local: [0; 2], active: false, at: 0, back: None, due: u64::MAX, asked: false, erase: false, commands: 0, pixels: 0,
            hidden: false,
        }
    }
    pub fn reset(&mut self) {
        self.regs = [0; 12];
        (self.active, self.due, self.asked, self.erase) = (false, u64::MAX, false, false);
    }

    pub fn read(&self, r: usize) -> u16 {
        match r {
            EDSR | LOPR | COPR => self.regs[r],
            // What it was told, all in one.
            MODR => 0x1000 | (self.regs[PTMR] & 2) << 7 | (self.regs[FBCR] & 0x1E) << 3 | self.regs[TVMR] & 15,
            _ => 0,
        }
    }
    pub fn write(&mut self, r: usize, v: u16, now: u64) {
        match r {
            TVMR | PTMR | EWDR | EWLR | EWRR => self.regs[r] = v,
            FBCR => {
                self.regs[r] = v;
                self.asked = true;
            }
            // (Stop.)
            6 => {
                self.active = false;
                self.due = u64::MAX;
            }
            _ => {}
        }
        if r == PTMR && v & 3 == 1 {
            self.start(now);
        }
    }

    fn start(&mut self, now: u64) {
        self.active = true;
        self.at = 0;
        self.back = None;
        self.regs[EDSR] &= !2;
        self.regs[COPR] = 0;
        self.commands = 0;
        self.pixels = 0;
        // (It takes a little while to get going.)
        self.due = now + 64;
    }

    /// The end of a frame's display, when what's been shown can be cleared.
    pub fn vblank_in(&mut self) {
        let manual = self.regs[FBCR] & 2 != 0;
        // Clearing during the blank, before a change.
        if std::mem::take(&mut self.erase) || manual && self.asked && self.regs[FBCR] & 1 != 0 && self.regs[TVMR] & 8 != 0 {
            self.clear(self.drawing ^ 1);
        }
    }
    /// The start of a frame: they may change places.
    pub fn frame(&mut self, now: u64) {
        let f = self.regs[FBCR];
        let asked = std::mem::take(&mut self.asked);
        let change = if f & 2 == 0 {
            // Every time, with the old one cleared once it's been shown.
            self.clear(self.drawing ^ 1);
            true
        } else {
            if asked && f & 1 == 0 {
                self.erase = true;
            }
            asked && f & 1 != 0
        };
        if change {
            self.drawing ^= 1;
            self.regs[EDSR] = self.regs[EDSR] >> 1 & 1;
            self.regs[LOPR] = self.regs[COPR];
            self.active = false;
            self.due = u64::MAX;
            if self.regs[PTMR] & 2 != 0 {
                self.start(now);
            }
        }
    }

    fn clear(&mut self, which: usize) {
        let (l, r, v) = (self.regs[EWLR], self.regs[EWRR], self.regs[EWDR]);
        let (x0, y0) = ((l >> 9 & 63) as usize * 8, (l & 511) as usize);
        let (x1, y1) = ((r >> 9) as usize * 8, (r & 511) as usize);
        let rotated = self.regs[TVMR] & 3 == 3;
        let wide = if rotated { 256 } else { 512 };
        let deep = if rotated { 512 } else { 256 };
        for y in y0..=y1.min(deep - 1) {
            let row = y * wide;
            if x1 > x0 {
                self.frames[which][row + x0.min(wide)..row + x1.min(wide)].fill(v);
            }
        }
    }

    /// Draws what's due by `now`. True if it's got to the end.
    pub fn run(&mut self, now: u64) -> bool {
        while self.active && self.due <= now {
            let at = (self.at & 0x7_FFE0) as usize / 2;
            let c: [u16; 16] = self.vram[at..at + 16].try_into().unwrap();
            self.regs[COPR] = (self.at >> 3) as u16;
            self.commands += 1;
            if c[0] & 0x8000 != 0 || self.commands > 0x1_0000 {
                self.active = false;
                self.due = u64::MAX;
                self.regs[EDSR] |= 2;
                return true;
            }
            let mut time = 16;
            // (The top bit of where to jump is to miss the command out.)
            if c[0] & 0x4000 == 0 {
                time += self.command(&c);
            }
            self.pixels += time;
            self.due += time;
            let next = self.at + 32;
            let link = (c[1] as u32) << 3;
            self.at = match c[0] >> 12 & 3 {
                0 => next,
                1 => link,
                2 => {
                    self.back.get_or_insert(next);
                    link
                }
                _ => self.back.take().unwrap_or(next),
            } & 0x7_FFE0;
        }
        false
    }

    fn command(&mut self, c: &[u16; 16]) -> u64 {
        let p = |i: usize, s: &Vdp1| Point { x: signed(c[6 + i * 2]) + s.local[0], y: signed(c[7 + i * 2]) + s.local[1] };
        match c[0] & 15 {
            8 | 11 => {
                self.user = [(c[6] & 0x3FF) as i32, (c[7] & 0x1FF) as i32, (c[10] & 0x3FF) as i32, (c[11] & 0x1FF) as i32];
                return 0;
            }
            9 => {
                self.system = [(c[10] & 0x3FF) as i32, (c[11] & 0x1FF) as i32];
                return 0;
            }
            10 => {
                self.local = [((c[6] << 5) as i16 >> 5) as i32, ((c[7] << 5) as i16 >> 5) as i32];
                return 0;
            }
            12.. => return 0,
            _ => {}
        }
        if self.hidden {
            return 0;
        }
        let pmod = c[2];
        let mode = self.regs[TVMR];
        let kind = c[0] & 15;
        let (w, h) = ((c[5] >> 8 & 63) as i32 * 8, (c[5] & 255) as i32);
        let mut style = Style {
            pmod, colour: c[3], source: (c[4] as u32) << 3 & !if pmod >> 3 & 7 == 5 { 15 } else { 0 }, width: w, textured: kind < 4, fill: kind < 5 && kind != 0,
            clip: [0, 0, self.system[0], self.system[1]], user: (pmod & 0x400 != 0).then_some(pmod & 0x200 == 0), bytes: mode & 1 != 0, big: mode & 3 == 3,
        };
        if style.user == Some(true) {
            // (Inside a window, that's all there's any need to look at.)
            style.clip = [self.user[0].max(0), self.user[1].max(0), self.user[2].min(self.system[0]), self.user[3].min(self.system[1])];
            style.user = None;
        }
        let shades: Option<[u16; 4]> = (pmod & 4 != 0).then(|| std::array::from_fn(|i| self.vram[((c[14] as usize) << 2) + i & 0x3_FFFF]));
        let quad = match kind {
            0 => {
                if w == 0 || h == 0 {
                    return 0;
                }
                let a = p(0, self);
                [a, Point { x: a.x + w - 1, y: a.y }, Point { x: a.x + w - 1, y: a.y + h - 1 }, Point { x: a.x, y: a.y + h - 1 }]
            }
            1 => {
                let a = p(0, self);
                let (dw, dh) = (signed(c[8]), signed(c[9]));
                let zoom = c[0] >> 8 & 15;
                let (x0, x1) = match zoom & 3 { 0 => (a.x, p(2, self).x), 1 => (a.x, a.x + dw), 2 => (a.x - dw / 2, a.x + (dw + 1) / 2), _ => (a.x - dw, a.x) };
                let (y0, y1) = match zoom >> 2 { 0 => (a.y, p(2, self).y), 1 => (a.y, a.y + dh), 2 => (a.y - dh / 2, a.y + (dh + 1) / 2), _ => (a.y - dh, a.y) };
                [Point { x: x0, y: y0 }, Point { x: x1, y: y0 }, Point { x: x1, y: y1 }, Point { x: x0, y: y1 }]
            }
            _ => [p(0, self), p(1, self), p(2, self), p(3, self)],
        };
        let g = shades.unwrap_or([0; 4]);
        let on = shades.is_some();
        match kind {
            5 | 7 => (0..4).map(|i| self.line(&style, quad[i], quad[(i + 1) & 3], 0, 0, on.then(|| (g[i], g[(i + 1) & 3])), 0)).sum(),
            6 => self.line(&style, quad[0], quad[1], 0, 0, on.then(|| (g[0], g[1])), 0),
            _ => {
                if w == 0 && style.textured {
                    return 0;
                }
                self.quad(&style, quad, c[0] >> 4 & 3, h, if on { Some(g) } else { None })
            }
        }
    }

    /// Lines across from the left side to the right, all the way down.
    fn quad(&mut self, s: &Style, q: [Point; 4], flip: u16, h: i32, g: Option<[u16; 4]>) -> u64 {
        // Nothing of it can be seen: it's soon over. (It only checks this if it's asked to.)
        let (left, right) = (q.iter().map(|p| p.x).min().unwrap(), q.iter().map(|p| p.x).max().unwrap());
        let (top, bottom) = (q.iter().map(|p| p.y).min().unwrap(), q.iter().map(|p| p.y).max().unwrap());
        if right < s.clip[0] || left > s.clip[2] || bottom < s.clip[1] || top > s.clip[3] {
            return 16;
        }
        let [a, b, c, d] = q;
        let n = (d.x - a.x).abs().max((d.y - a.y).abs()).max((c.x - b.x).abs()).max((c.y - b.y).abs());
        let edge = |a: i32, b: i32| Step::new(a, b, n);
        let (mut lx, mut ly, mut rx, mut ry) = (edge(a.x, d.x), edge(a.y, d.y), edge(b.x, c.x), edge(b.y, c.y));
        // Down the texture: as many of each row as it takes.
        let (v0, v1) = if flip & 2 != 0 { (h - 1, 0) } else { (0, h - 1) };
        let row = |i: i32| if n == 0 { v0 } else if v1 >= v0 { v0 + ((i as i64 * h as i64) / (n as i64 + 1)) as i32 } else { v0 - ((i as i64 * h as i64) / (n as i64 + 1)) as i32 };
        let mut shade = g.map(|g| (Shade::new(g[0], g[3], n), Shade::new(g[1], g[2], n)));
        let mut time = 0;
        for i in 0..=n {
            let (l, r) = (Point { x: lx.get(), y: ly.get() }, Point { x: rx.get(), y: ry.get() });
            time += self.line(s, l, r, row(i), flip & 1, shade.map(|(a, b)| (a.get(), b.get())), 1);
            lx.next();
            ly.next();
            rx.next();
            ry.next();
            if let Some((a, b)) = &mut shade {
                a.next();
                b.next();
            }
        }
        time
    }

    /// One line, of a picture's row or of a colour.
    fn line(&mut self, s: &Style, a: Point, b: Point, row: i32, flip: u16, g: Option<(u16, u16)>, _of: u8) -> u64 {
        let (dx, dy) = (b.x - a.x, b.y - a.y);
        let n = dx.abs().max(dy.abs());
        if a.x.max(b.x) < s.clip[0] || a.x.min(b.x) > s.clip[2] || a.y.max(b.y) < s.clip[1] || a.y.min(b.y) > s.clip[3] {
            return 8;
        }
        let (sx, sy) = (dx.signum(), dy.signum());
        let across = dx.abs() >= dy.abs();
        let (long, short) = if across { (dx.abs(), dy.abs()) } else { (dy.abs(), dx.abs()) };
        let mut err = -long;
        let mut at = a;
        let mut shade = g.map(|(a, b)| Shade::new(a, b, n));
        let w = s.width;
        // Along the texture, looking at every dot it passes, as an end code may be among them.
        let mut u = -1;
        let mut texel = Texel { v: 0, clear: true };
        let mut ends = 0;
        let kind = s.pmod >> 3 & 7;
        let half = s.pmod & 0x1000 != 0 && w > n + 1;
        let mut time = 8;
        let solid = Texel { v: s.colour, clear: false };
        for i in 0..=n {
            if s.textured {
                let to = if n == 0 { 0 } else { ((i as i64 * w as i64) / (n as i64 + 1)) as i32 };
                while u < to {
                    // (At double speed it only looks at every other one.)
                    u = if half { (u + 2).min(to) | (u & 1) } else { u + 1 };
                    let x = if flip != 0 { w - 1 - u.min(w - 1) } else { u.min(w - 1) };
                    texel = self.texel(s, kind, x, row);
                    time += 1;
                    if texel.v == u16::MAX && texel.clear && s.pmod & 0x80 == 0 && self.is_end(s, kind, x, row) {
                        ends += 1;
                        if ends == 2 && !half {
                            return time;
                        }
                    }
                }
            } else {
                texel = solid;
                time += 1;
            }
            if !texel.clear {
                self.plot(s, at.x, at.y, texel.v, &shade);
            }
            // On to the next.
            err += 2 * short;
            if err >= 0 && i < n {
                err -= 2 * long;
                if s.fill && !texel.clear {
                    // Round the corner, so that the next line down doesn't leave a hole.
                    let (x, y) = if across { if sx == sy { (at.x + sx, at.y) } else { (at.x, at.y + sy) } } else if sx == sy { (at.x + sx, at.y) } else { (at.x, at.y + sy) };
                    self.plot(s, x, y, texel.v, &shade);
                }
                if across { at.y += sy } else { at.x += sx }
            }
            if across { at.x += sx } else { at.y += sy }
            if let Some(g) = &mut shade {
                g.next();
            }
        }
        time
    }

    #[inline(always)]
    fn byte(&self, a: u32) -> u8 {
        (self.vram[(a >> 1) as usize & 0x3_FFFF] >> (8 * (!a & 1))) as u8
    }
    fn is_end(&self, s: &Style, kind: u16, x: i32, y: i32) -> bool {
        let o = (y * s.width + x) as u32;
        match kind {
            0 | 1 => self.byte(s.source + o / 2) >> (4 * (!o & 1)) & 15 == 15,
            2..=4 => self.byte(s.source + o) == 255,
            _ => self.vram[(s.source / 2 + o) as usize & 0x3_FFFF] == 0x7FFF,
        }
    }
    /// A dot of the picture. An end code comes back as FFFF, and clear.
    #[inline(always)]
    fn texel(&self, s: &Style, kind: u16, x: i32, y: i32) -> Texel {
        let o = (y * s.width + x) as u32;
        let ends = s.pmod & 0x80 == 0;
        let solid = s.pmod & 0x40 != 0;
        const END: Texel = Texel { v: u16::MAX, clear: true };
        match kind {
            0 | 1 => {
                let d = (self.byte(s.source + o / 2) >> (4 * (!o & 1)) & 15) as u16;
                if d == 15 && ends {
                    return END;
                }
                let clear = d == 0 && !solid;
                Texel { v: if kind == 0 { s.colour & 0xFFF0 | d } else { self.vram[((s.colour as usize) << 2) + d as usize & 0x3_FFFF] }, clear }
            }
            2..=4 => {
                let d = self.byte(s.source + o) as u16;
                if d == 255 && ends {
                    return END;
                }
                let bits = [0x3F, 0x7F, 0xFF][kind as usize - 2];
                Texel { v: s.colour & !bits | d & bits, clear: d == 0 && !solid }
            }
            _ => {
                let d = self.vram[(s.source / 2 + o) as usize & 0x3_FFFF];
                if d == 0x7FFF && ends {
                    return END;
                }
                Texel { v: d, clear: d < 0x4000 && !solid }
            }
        }
    }

    #[inline(always)]
    fn plot(&mut self, s: &Style, x: i32, y: i32, c: u16, shade: &Option<Shade>) {
        if x < s.clip[0] || y < s.clip[1] || x > s.clip[2] || y > s.clip[3] {
            return;
        }
        if s.user == Some(false) && x >= self.user[0] && x <= self.user[2] && y >= self.user[1] && y <= self.user[3] {
            return;
        }
        if s.pmod & 0x100 != 0 && (x ^ y) & 1 != 0 {
            return;
        }
        let mut y = y;
        if self.regs[FBCR] & 8 != 0 {
            // Double density: every other line, whichever this frame's for.
            if (y & 1) as u16 != self.regs[FBCR] >> 2 & 1 {
                return;
            }
            y >>= 1;
        }
        let f = &mut self.frames[self.drawing];
        if s.bytes {
            let at = if s.big { (y as usize & 511) << 9 | x as usize & 511 } else { (y as usize & 255) << 10 | x as usize & 1023 };
            let p = &mut f[at >> 1 & 0x1_FFFF];
            *p = if at & 1 == 0 { *p & 0xFF | c << 8 } else { *p & 0xFF00 | c & 0xFF };
            return;
        }
        let p = &mut f[(y as usize & 255) << 9 | x as usize & 511];
        if s.pmod & 0x8000 != 0 {
            // Only the top bit: this is what shadows are picked out with.
            *p |= 0x8000;
            return;
        }
        let c = match shade { Some(g) => g.add(c), None => c };
        *p = match s.pmod & 3 {
            0 => c,
            1 => if *p & 0x8000 != 0 { *p >> 1 & 0x3DEF | 0x8000 } else { *p },
            2 => c >> 1 & 0x3DEF | c & 0x8000,
            _ => if *p & 0x8000 != 0 { half(c, *p) } else { c },
        };
    }

    /// The commands in the list as it stands, for a debugger: each one's address and words.
    pub fn list(&self, most: usize) -> Vec<(u32, [u16; 16])> {
        let (mut at, mut back, mut out) = (0u32, None, vec![]);
        while out.len() < most {
            let i = (at & 0x7_FFE0) as usize / 2;
            let c: [u16; 16] = self.vram[i..i + 16].try_into().unwrap();
            out.push((at, c));
            if c[0] & 0x8000 != 0 {
                break;
            }
            let link = (c[1] as u32) << 3;
            at = match c[0] >> 12 & 3 { 0 => at + 32, 1 => link, 2 => { back.get_or_insert(at + 32); link } _ => back.take().unwrap_or(at + 32) } & 0x7_FFE0;
        }
        out
    }
    /// Where a character pattern's dots are as colours of the frame buffer, for showing: none where it's clear.
    pub fn picture(&self, c: &[u16; 16]) -> (usize, usize, Vec<Option<u16>>) {
        let (w, h) = ((c[5] >> 8 & 63) as usize * 8, (c[5] & 255) as usize);
        let kind = c[2] >> 3 & 7;
        let s = Style { pmod: c[2], colour: c[3], source: (c[4] as u32) << 3, width: w as i32, textured: true, fill: false, clip: [0; 4], user: None, bytes: false, big: false };
        (w, h, (0..w * h).map(|i| { let t = self.texel(&s, kind, (i % w) as i32, (i / w) as i32); (!t.clear).then_some(t.v) }).collect())
    }
}

#[derive(Clone, Copy)]
struct Texel {
    v: u16,
    clear: bool,
}

#[inline(always)]
fn half(a: u16, b: u16) -> u16 {
    // The middle of each colour, all three at once.
    ((a & 0x7FFF) + (b & 0x7FFF) - ((a ^ b) & 0x0421)) >> 1 | 0x8000
}

pub const COMMANDS: [&str; 12] = ["Normal sprite", "Scaled sprite", "Distorted sprite", "Distorted sprite", "Polygon", "Polyline", "Line", "Polyline", "User clipping", "System clipping", "Local coordinates", "User clipping"];

#[cfg(test)]
mod tests {
    use super::*;

    fn draw(list: &[[u16; 16]], also: impl Fn(&mut Vdp1)) -> Vdp1 {
        let mut v = Vdp1::new();
        let mut clip = [0; 16];
        (clip[0], clip[10], clip[11]) = (9, 319, 223);
        let mut at = 0;
        for c in std::iter::once(&clip).chain(list) {
            v.vram[at..at + 16].copy_from_slice(c);
            at += 16;
        }
        v.vram[at] = 0x8000;
        also(&mut v);
        v.write(PTMR, 1, 0);
        assert!(v.run(10_000_000));
        v
    }
    fn at(v: &Vdp1, x: usize, y: usize) -> u16 {
        v.frames[v.drawing][y * 512 + x]
    }
    fn command(kind: u16, pmod: u16, colour: u16, points: [i16; 8]) -> [u16; 16] {
        let mut c = [0; 16];
        (c[0], c[2], c[3]) = (kind, pmod, colour);
        points.iter().enumerate().for_each(|(i, p)| c[6 + i] = *p as u16);
        c
    }

    #[test]
    fn polygons_have_no_holes() {
        for q in [[10, 10, 60, 20, 50, 70, 5, 50], [100, 5, 140, 45, 100, 85, 60, 45], [20, 100, 90, 110, 95, 180, 30, 150], [-5, -5, 30, 3, 33, 40, -9, 35]] {
            let v = draw(&[command(4, 0xC0, 0x801F, q)], |_| {});
            // Every row of it's drawn from one side to the other.
            let (mut rows, mut total) = (0, 0);
            for y in 0..224 {
                let row: Vec<usize> = (0..320).filter(|x| at(&v, *x, y) != 0).collect();
                if let (Some(a), Some(b)) = (row.first(), row.last()) {
                    assert_eq!(b - a + 1, row.len(), "{q:?} row {y}");
                    rows += 1;
                    total += row.len();
                }
            }
            assert!(rows > 30 && total > 1000, "{q:?}: {rows} rows, {total}");
        }
    }

    #[test]
    fn sprites() {
        // Eight by two, in sixteen colours: turned over each way, and twice the size.
        let mut one = command(0, 0x80, 0x1230, [8, 8, 0, 0, 0, 0, 0, 0]);
        (one[4], one[5]) = (0x1000 >> 2, 1 << 8 | 2);
        let mut flipped = one;
        (flipped[0], flipped[6]) = (0x30, 40);
        let mut big = one;
        (big[0], big[6], big[10], big[11]) = (1, 80, 80 + 15, 8 + 3);
        let v = draw(&[one, flipped, big], |v| v.vram[0x1000..0x1004].copy_from_slice(&[0x1023, 0x4567, 0x89AB, 0xCDEF]));
        let row = |x: usize, y: usize, n: usize| (0..n).map(|i| at(&v, x + i, y)).collect::<Vec<_>>();
        assert_eq!(row(8, 8, 8), [0x1231, 0, 0x1232, 0x1233, 0x1234, 0x1235, 0x1236, 0x1237]);
        assert_eq!(row(40, 8, 8), [0x123F, 0x123E, 0x123D, 0x123C, 0x123B, 0x123A, 0x1239, 0x1238]);
        assert_eq!(row(80, 9, 6), [0x1231, 0x1231, 0, 0, 0x1232, 0x1232]);
        assert_eq!(row(80, 11, 2), [0x1238, 0x1238]);
    }

    #[test]
    fn end_codes_and_mixing() {
        // The second end code stops the row.
        let mut one = command(0, 0, 0x100, [0, 0, 0, 0, 0, 0, 0, 0]);
        (one[4], one[5]) = (0x1000 >> 2, 1 << 8 | 1);
        // Half and half with what's there; a shadow; and a mesh.
        let back = command(4, 0xC0, 0xFFFF, [0, 10, 9, 10, 9, 19, 0, 19]);
        let half = command(4, 0xC3, 0x8000, [0, 10, 4, 10, 4, 14, 0, 14]);
        let shadow = command(4, 0xC1, 0, [5, 10, 9, 10, 9, 14, 5, 14]);
        let mesh = command(4, 0x1C0, 0x8001, [0, 15, 9, 15, 9, 19, 0, 19]);
        let v = draw(&[one, back, half, shadow, mesh], |v| v.vram[0x1000..0x1002].copy_from_slice(&[0x12F3, 0xF456]));
        assert_eq!((0..8).map(|x| at(&v, x, 0)).collect::<Vec<_>>(), [0x101, 0x102, 0, 0x103, 0, 0, 0, 0]);
        assert_eq!((at(&v, 2, 12), at(&v, 7, 12), at(&v, 1, 15), at(&v, 0, 15)), (0xBDEF, 0xBDEF, 0x8001, 0xFFFF));
    }

    #[test]
    fn shading() {
        let mut p = command(4, 0xC4, 0xC210, [0, 0, 31, 0, 31, 31, 0, 31]);
        p[14] = 0x1000 >> 2;
        let v = draw(&[p], |v| v.vram[0x1000..0x1004].copy_from_slice(&[0x4200, 0x421F, 0x421F, 0x4200]));
        assert_eq!((at(&v, 0, 5), at(&v, 31, 5)), (0xC200, 0xC21F));
        assert!((0..31).all(|x| at(&v, x, 9) & 31 <= at(&v, x + 1, 9) & 31));
    }

    #[test]
    fn frames_change() {
        let mut v = Vdp1::new();
        // Every frame: what was shown is cleared, ready to draw in.
        v.write(EWDR, 0x1234, 0);
        v.write(EWRR, 40 << 9 | 223, 0);
        v.frame(0);
        assert_eq!((v.drawing, v.frames[1][319], v.frames[1][320], v.frames[1][224 * 512]), (1, 0x1234, 0, 0));
        // By hand: nothing until it's asked for.
        v.write(FBCR, 2, 0);
        v.frame(0);
        assert_eq!(v.drawing, 1);
        v.write(FBCR, 3, 0);
        v.frame(0);
        assert_eq!(v.drawing, 0);
        v.frame(0);
        assert_eq!(v.drawing, 0);
    }
}
