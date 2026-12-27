//! What each instruction does.

use super::*;

/// An operand's size in bits, as a mask.
#[inline(always)]
fn mask(size: u32) -> u32 {
    match size {
        1 => 0xFF,
        2 => 0xFFFF,
        _ => 0xFFFF_FFFF,
    }
}
#[inline(always)]
fn top(size: u32) -> u32 {
    1 << (size * 8 - 1)
}
#[inline(always)]
fn extend(v: u32, size: u32) -> u32 {
    match size {
        1 => v as u8 as i8 as u32,
        2 => v as u16 as i16 as u32,
        _ => v,
    }
}
fn step_of(size: u32, r: usize) -> u32 {
    if size == 1 && r == 7 { 2 } else { size }
}

/// Where an operand is.
#[derive(Clone, Copy, PartialEq)]
enum At {
    D(usize),
    A(usize),
    Memory(u32),
    Immediate,
}

impl Cpu {
    // MARK: Flags

    #[inline(always)]
    fn logic(&mut self, v: u32, size: u32) {
        self.n = v & top(size) != 0;
        self.z = v & mask(size) == 0;
        (self.v, self.c) = (false, false);
    }
    #[inline(always)]
    fn add(&mut self, s: u32, d: u32, size: u32) -> u32 {
        let r = d.wrapping_add(s) & mask(size);
        let (s, d) = (s & mask(size), d & mask(size));
        self.c = r < d;
        self.x = self.c;
        self.v = (s ^ r) & (d ^ r) & top(size) != 0;
        self.n = r & top(size) != 0;
        self.z = r == 0;
        r
    }
    #[inline(always)]
    fn compare(&mut self, s: u32, d: u32, size: u32) -> u32 {
        let (s, d) = (s & mask(size), d & mask(size));
        let r = d.wrapping_sub(s) & mask(size);
        self.c = s > d;
        self.v = (s ^ d) & (r ^ d) & top(size) != 0;
        self.n = r & top(size) != 0;
        self.z = r == 0;
        r
    }
    #[inline(always)]
    fn sub(&mut self, s: u32, d: u32, size: u32) -> u32 {
        let r = self.compare(s, d, size);
        self.x = self.c;
        r
    }
    fn addx(&mut self, s: u32, d: u32, size: u32) -> u32 {
        let (s, d) = (s & mask(size), d & mask(size));
        let r = d as u64 + s as u64 + self.x as u64;
        let v = r as u32 & mask(size);
        self.c = r > mask(size) as u64;
        self.x = self.c;
        self.v = (s ^ v) & (d ^ v) & top(size) != 0;
        self.n = v & top(size) != 0;
        self.z &= v == 0;
        v
    }
    fn subx(&mut self, s: u32, d: u32, size: u32) -> u32 {
        let (s, d) = (s & mask(size), d & mask(size));
        let r = (d as u64).wrapping_sub(s as u64).wrapping_sub(self.x as u64);
        let v = r as u32 & mask(size);
        self.c = r >> 63 != 0;
        self.x = self.c;
        self.v = (s ^ d) & (v ^ d) & top(size) != 0;
        self.n = v & top(size) != 0;
        self.z &= v == 0;
        v
    }
    fn abcd(&mut self, s: u32, d: u32) -> u32 {
        let lo = (s & 15) + (d & 15) + self.x as u32;
        let hi = (s & 0xF0) + (d & 0xF0);
        let plain = hi + lo;
        let mut r = plain + if lo > 9 { 6 } else { 0 };
        self.c = r & 0x3F0 > 0x90;
        if self.c {
            r += 0x60;
        }
        self.x = self.c;
        self.v = plain & 0x80 == 0 && r & 0x80 != 0;
        self.n = r & 0x80 != 0;
        self.z &= r & 0xFF == 0;
        r & 0xFF
    }
    fn sbcd(&mut self, s: u32, d: u32) -> u32 {
        let x = self.x as u32;
        let lo = (d & 15).wrapping_sub(s & 15).wrapping_sub(x);
        let hi = (d & 0xF0).wrapping_sub(s & 0xF0);
        let plain = hi.wrapping_add(lo);
        let mut r = plain;
        let mut six = 0;
        if lo & 0xF0 != 0 {
            r = r.wrapping_sub(6);
            six = 6;
        }
        if d.wrapping_sub(s).wrapping_sub(x) & 0x100 != 0 {
            r = r.wrapping_sub(0x60);
        }
        self.c = d.wrapping_sub(s).wrapping_sub(six).wrapping_sub(x) & 0x300 > 0xFF;
        self.x = self.c;
        self.v = plain & 0x80 != 0 && r & 0x80 == 0;
        self.n = r & 0x80 != 0;
        self.z &= r & 0xFF == 0;
        r & 0xFF
    }

    #[inline(always)]
    fn condition(&self, c: u16) -> bool {
        match c & 15 {
            0 => true,
            1 => false,
            2 => !self.c && !self.z,
            3 => self.c || self.z,
            4 => !self.c,
            5 => self.c,
            6 => !self.z,
            7 => self.z,
            8 => !self.v,
            9 => self.v,
            10 => !self.n,
            11 => self.n,
            12 => self.n == self.v,
            13 => self.n != self.v,
            14 => !self.z && self.n == self.v,
            _ => self.z || self.n != self.v,
        }
    }

    // MARK: Addresses

    /// The address with an index, from its extension word.
    fn indexed<B: Bus>(&mut self, b: &mut B, base: u32) -> Res<u32> {
        let w = self.ext(b)?;
        Ok(self.index(base, w))
    }
    fn index(&self, base: u32, w: u16) -> u32 {
        let r = (w >> 12 & 7) as usize;
        let i = if w & 0x8000 != 0 { self.a[r] } else { self.d[r] };
        let i = if w & 0x800 != 0 { i } else { i as u16 as i16 as u32 };
        base.wrapping_add(w as u8 as i8 as u32).wrapping_add(i)
    }

    /// The address of an operand in memory. `-(An)` takes two clocks, unless it's a MOVE's destination.
    pub(super) fn address<B: Bus>(&mut self, b: &mut B, mode: u16, r: usize, size: u32) -> Res<u32> {
        Ok(match mode {
            2 => self.a[r],
            3 => {
                let a = self.a[r];
                self.a[r] = a.wrapping_add(step_of(size, r));
                a
            }
            4 => {
                b.idle(2);
                let a = self.a[r].wrapping_sub(step_of(size, r));
                self.a[r] = a;
                a
            }
            5 => {
                let d = self.ext(b)? as i16 as u32;
                self.a[r].wrapping_add(d)
            }
            6 => {
                b.idle(2);
                self.indexed(b, self.a[r])?
            }
            _ => match r {
                0 => self.ext(b)? as i16 as u32,
                1 => self.ext32(b)?,
                2 => {
                    let base = self.pc.wrapping_add(2);
                    base.wrapping_add(self.ext(b)? as i16 as u32)
                }
                3 => {
                    b.idle(2);
                    let base = self.pc.wrapping_add(2);
                    self.indexed(b, base)?
                }
                _ => return self.illegal(b).and(Err(Fault)),
            },
        })
    }

    /// Finds an operand and reads it.
    #[inline]
    fn operand<B: Bus>(&mut self, b: &mut B, mode: u16, r: usize, size: u32) -> Res<(At, u32)> {
        Ok(match mode {
            0 => (At::D(r), self.d[r] & mask(size)),
            1 => (At::A(r), self.a[r] & mask(size)),
            7 if r == 4 => {
                let v = if size == 4 { self.ext32(b)? } else { self.ext(b)? as u32 & mask(size) };
                (At::Immediate, v)
            }
            _ => {
                let a = self.address(b, mode, r, size)?;
                let v = self.read_operand(b, a, size, mode, r)?;
                (At::Memory(a), v)
            }
        })
    }
    #[inline(always)]
    fn read_operand<B: Bus>(&mut self, b: &mut B, a: u32, size: u32, mode: u16, r: usize) -> Res<u32> {
        if size > 1 && a & 1 != 0 {
            // Where it says it was depends on how much it had read ahead.
            self.slip = match mode {
                4 if size == 2 => 4,
                2..=4 => 2,
                7 if r < 2 => 2,
                _ => 0,
            };
            if mode == 3 && size == 4 {
                self.a[r] = a;
            }
        }
        if mode == 7 && r >= 2 {
            // Relative to PC, it's read as part of the program.
            return self.read_as(b, a, size, self.program());
        }
        self.read(b, a, size)
    }
    fn source<B: Bus>(&mut self, b: &mut B, size: u32) -> Res<u32> {
        let (mode, r) = (self.ir >> 3 & 7, (self.ir & 7) as usize);
        Ok(self.operand(b, mode, r, size)?.1)
    }

    /// Puts an operand's new value back: in memory, after the next instruction's been fetched.
    #[inline]
    fn finish<B: Bus>(&mut self, b: &mut B, at: At, size: u32, v: u32) -> Res<()> {
        self.prefetch(b)?;
        self.put(b, at, size, v)
    }
    #[inline(always)]
    fn put<B: Bus>(&mut self, b: &mut B, at: At, size: u32, v: u32) -> Res<()> {
        match at {
            At::D(r) => self.set_d(r, size, v),
            At::A(r) => self.a[r] = v,
            At::Memory(a) => self.write_back(b, a, size, v)?,
            At::Immediate => {}
        }
        Ok(())
    }
    #[inline(always)]
    fn set_d(&mut self, r: usize, size: u32, v: u32) {
        self.d[r] = self.d[r] & !mask(size) | v & mask(size);
    }

    /// Whether an addressing mode's one of these: a bit for each of the twelve, Dn first.
    fn allowed(&self, modes: u16) -> bool {
        let (m, r) = (self.ir >> 3 & 7, self.ir & 7);
        let i = if m < 7 { m } else { 7 + r };
        i < 12 && modes >> i & 1 != 0
    }

    // MARK: Decoding

    pub(super) fn execute<B: Bus>(&mut self, b: &mut B) -> Res<()> {
        let op = self.ir;
        let y = (op & 7) as usize;
        let x = (op >> 9 & 7) as usize;
        match op >> 12 {
            0 => self.group_0(b),
            1..=3 => self.move_(b),
            4 => self.group_4(b),
            5 => self.group_5(b),
            6 => self.branch(b),
            7 => {
                if op & 0x100 != 0 {
                    return self.illegal(b);
                }
                let v = op as u8 as i8 as u32;
                self.d[x] = v;
                self.logic(v, 4);
                self.prefetch(b)
            }
            8 => match op >> 6 & 7 {
                3 => self.divide_word(b, false),
                7 => self.divide_word(b, true),
                4 if op >> 4 & 3 == 0 => self.decimal(b, true),
                _ => self.logical(b, |d, s| d | s),
            },
            9 | 13 => {
                let add = op >> 12 == 13;
                match op >> 6 & 7 {
                    3 | 7 => {
                        let size = if op & 0x100 != 0 { 4 } else { 2 };
                        let v = extend(self.source(b, size)?, size);
                        let short = size == 2 || self.short_long();
                        self.prefetch(b)?;
                        b.idle(if short { 4 } else { 2 });
                        self.a[x] = if add { self.a[x].wrapping_add(v) } else { self.a[x].wrapping_sub(v) };
                        Ok(())
                    }
                    4..=6 if op >> 4 & 3 == 0 => {
                        let size = 1 << (op >> 6 & 3);
                        let f = if add { Self::addx } else { Self::subx };
                        if op & 8 == 0 {
                            let r = f(self, self.d[y], self.d[x], size);
                            self.prefetch(b)?;
                            if size == 4 {
                                b.idle(4);
                            }
                            self.set_d(x, size, r);
                            return Ok(());
                        }
                        b.idle(2);
                        let (s, _) = self.down(b, y, size)?;
                        let (d, a) = self.down(b, x, size)?;
                        let r = f(self, s, d, size);
                        if size == 4 {
                            self.write(b, a.wrapping_add(2), 2, r & 0xFFFF)?;
                            self.prefetch(b)?;
                            return self.write(b, a, 2, r >> 16);
                        }
                        self.prefetch(b)?;
                        self.write(b, a, size, r)
                    }
                    _ => self.arithmetic(b, add),
                }
            }
            11 => match op >> 6 & 7 {
                3 | 7 => {
                    let size = if op & 0x100 != 0 { 4 } else { 2 };
                    let v = extend(self.source(b, size)?, size);
                    self.compare(v, self.a[x], 4);
                    self.prefetch(b)?;
                    b.idle(2);
                    Ok(())
                }
                0..=2 => {
                    let size = 1 << (op >> 6 & 3);
                    if size == 1 && op >> 3 & 7 == 1 {
                        return self.illegal(b);
                    }
                    let v = self.source(b, size)?;
                    self.compare(v, self.d[x], size);
                    self.prefetch(b)?;
                    if size == 4 {
                        b.idle(2);
                    }
                    Ok(())
                }
                _ => {
                    let size = 1 << (op >> 6 & 3);
                    if op >> 3 & 7 == 1 {
                        // CMPM
                        self.slip = 4;
                        if self.a[y] & 1 != 0 && size > 1 {
                            self.a[y] = self.a[y].wrapping_add(2);
                            self.read(b, self.a[y].wrapping_sub(2), size)?;
                        }
                        let s = self.up(b, y, size)?;
                        let d = self.up(b, x, size)?;
                        self.compare(s, d, size);
                        return self.prefetch(b);
                    }
                    if !self.allowed(0x1FD) {
                        return self.illegal(b);
                    }
                    let (at, d) = self.operand(b, op >> 3 & 7, y, size)?;
                    let r = d ^ self.d[x] & mask(size);
                    self.logic(r, size);
                    self.finish(b, at, size, r)?;
                    if size == 4 && matches!(at, At::D(_)) {
                        b.idle(4);
                    }
                    Ok(())
                }
            },
            12 => match op >> 6 & 7 {
                3 | 7 => {
                    if !self.allowed(0xFFD) {
                        return self.illegal(b);
                    }
                    let signed = op & 0x100 != 0;
                    let s = self.source(b, 2)?;
                    let d = self.d[x] & 0xFFFF;
                    let r = if signed { extend(s, 2).wrapping_mul(extend(d, 2)) } else { s * d };
                    let ones = if signed { (s << 1 ^ s) & 0xFFFF } else { s }.count_ones();
                    self.logic(r, 4);
                    self.prefetch(b)?;
                    b.idle(34 + 2 * ones);
                    self.d[x] = r;
                    Ok(())
                }
                4 if op >> 4 & 3 == 0 => self.decimal(b, false),
                5 | 6 if op >> 3 & 7 <= 1 && !(op >> 6 & 7 == 6 && op >> 3 & 7 == 0) => {
                    // EXG
                    match op >> 3 & 31 {
                        0b01000 => self.d.swap(x, y),
                        0b01001 => self.a.swap(x, y),
                        _ => std::mem::swap(&mut self.d[x], &mut self.a[y]),
                    }
                    self.prefetch(b)?;
                    b.idle(2);
                    Ok(())
                }
                _ => self.logical(b, |d, s| d & s),
            },
            14 => self.shift(b),
            _ => self.illegal(b),
        }
    }

    /// Whether the source of a long operation is a register or immediate, which take two clocks more.
    fn short_long(&self) -> bool {
        matches!(self.ir >> 3 & 7, 0 | 1) || self.ir & 0x3F == 0x3C
    }

    fn down<B: Bus>(&mut self, b: &mut B, r: usize, size: u32) -> Res<(u32, u32)> {
        let a = self.a[r].wrapping_sub(step_of(size, r));
        if size == 4 {
            // The low word first.
            self.slip = 4;
            let lo = self.read(b, a.wrapping_add(2), 2)?;
            self.a[r] = a;
            return Ok((self.read(b, a, 2)? << 16 | lo, a));
        }
        self.a[r] = a;
        self.slip = 4;
        Ok((self.read(b, a, size)?, a))
    }
    fn up<B: Bus>(&mut self, b: &mut B, r: usize, size: u32) -> Res<u32> {
        let v = self.read(b, self.a[r], size)?;
        self.a[r] = self.a[r].wrapping_add(step_of(size, r));
        Ok(v)
    }

    /// ADD and SUB.
    fn arithmetic<B: Bus>(&mut self, b: &mut B, add: bool) -> Res<()> {
        let op = self.ir;
        let (x, y) = ((op >> 9 & 7) as usize, (op & 7) as usize);
        let size = 1 << (op >> 6 & 3);
        let f = if add { Self::add } else { Self::sub };
        if op & 0x100 == 0 {
            if size == 1 && op >> 3 & 7 == 1 || !self.allowed(0xFFF) {
                return self.illegal(b);
            }
            let s = self.source(b, size)?;
            let r = f(self, s, self.d[x], size);
            let short = self.short_long();
            self.prefetch(b)?;
            if size == 4 {
                b.idle(if short { 4 } else { 2 });
            }
            self.set_d(x, size, r);
            return Ok(());
        }
        if !self.allowed(0x1FC) {
            return self.illegal(b);
        }
        let (at, d) = self.operand(b, op >> 3 & 7, y, size)?;
        let r = f(self, self.d[x], d, size);
        self.finish(b, at, size, r)
    }

    /// AND and OR.
    fn logical<B: Bus>(&mut self, b: &mut B, f: fn(u32, u32) -> u32) -> Res<()> {
        let op = self.ir;
        let (x, y) = ((op >> 9 & 7) as usize, (op & 7) as usize);
        let size = 1 << (op >> 6 & 3);
        if op & 0x100 == 0 {
            if !self.allowed(0xFFD) {
                return self.illegal(b);
            }
            let s = self.source(b, size)?;
            let r = f(self.d[x], s) & mask(size);
            self.logic(r, size);
            let short = self.short_long();
            self.prefetch(b)?;
            if size == 4 {
                b.idle(if short { 4 } else { 2 });
            }
            self.set_d(x, size, r);
            return Ok(());
        }
        if !self.allowed(0x1FC) {
            return self.illegal(b);
        }
        let (at, d) = self.operand(b, op >> 3 & 7, y, size)?;
        let r = f(d, self.d[x]) & mask(size);
        self.logic(r, size);
        self.finish(b, at, size, r)
    }

    /// ABCD and SBCD.
    fn decimal<B: Bus>(&mut self, b: &mut B, sub: bool) -> Res<()> {
        let (x, y) = ((self.ir >> 9 & 7) as usize, (self.ir & 7) as usize);
        let f = if sub { Self::sbcd } else { Self::abcd };
        if self.ir & 8 == 0 {
            let r = f(self, self.d[y] & 0xFF, self.d[x] & 0xFF);
            self.prefetch(b)?;
            b.idle(2);
            self.set_d(x, 1, r);
            return Ok(());
        }
        b.idle(2);
        let (s, _) = self.down(b, y, 1)?;
        let (d, a) = self.down(b, x, 1)?;
        let r = f(self, s, d);
        self.prefetch(b)?;
        self.write(b, a, 1, r)
    }

    // MARK: MOVE

    fn move_<B: Bus>(&mut self, b: &mut B) -> Res<()> {
        let op = self.ir;
        let size = match op >> 12 {
            1 => 1,
            2 => 4,
            _ => 2,
        };
        let (mode, r) = (op >> 6 & 7, (op >> 9 & 7) as usize);
        if op >> 3 & 7 == 7 && op & 7 > 4 || mode == 7 && r > 1 || size == 1 && (op >> 3 & 7 == 1 || mode == 1) {
            return self.illegal(b);
        }
        let v = self.source(b, size)?;
        let flags = self.ccr();
        match mode {
            0 => {
                self.set_d(r, size, v);
                self.logic(v, size);
                self.prefetch(b)
            }
            1 => {
                self.a[r] = extend(v, size);
                self.prefetch(b)
            }
            2 | 3 => {
                let a = self.a[r];
                self.logic(v, size);
                if a & 1 != 0 && size == 4 {
                    self.half_done(flags, v);
                }
                self.slip = 4;
                self.write(b, a, size, v)?;
                if mode == 3 {
                    self.a[r] = a.wrapping_add(step_of(size, r));
                }
                self.prefetch(b)
            }
            4 => {
                self.logic(v, size);
                self.prefetch(b)?;
                self.slip = 2;
                let a = self.a[r].wrapping_sub(step_of(size, r));
                if size == 4 {
                    // (The low word first.)
                    self.write(b, a.wrapping_add(2), 2, v & 0xFFFF)?;
                    self.a[r] = a;
                    return self.write(b, a, 2, v >> 16);
                }
                self.a[r] = a;
                if a & 1 != 0 && size == 2 {
                    self.op = self.ir;
                }
                self.write(b, a, size, v)
            }
            7 if r == 1 && !self.short_long() => {
                // The address's second half is taken without waiting for what follows it.
                let h = self.ext(b)? as u32;
                let a = h << 16 | self.irc as u32;
                self.logic(v, if a & 1 != 0 && size == 4 { 2 } else { size });
                self.slip = 2;
                self.write(b, a, size, v)?;
                self.ext(b)?;
                self.prefetch(b)
            }
            _ => {
                let a = self.address(b, mode, r, size)?;
                self.logic(v, size);
                self.slip = 2;
                if a & 1 != 0 && size == 4 && mode < 7 && self.short_long() {
                    (self.v, self.c) = (flags & 2 != 0, flags & 1 != 0);
                }
                self.write(b, a, size, v)?;
                self.prefetch(b)
            }
        }
    }
    /// The flags as a long MOVE to an odd address leaves them, not having finished.
    fn half_done(&mut self, flags: u16, v: u32) {
        if self.short_long() {
            self.set_ccr(flags);
        } else {
            self.logic(v, 2);
        }
    }

    // MARK: 0xxx: immediates, bits, MOVEP

    fn group_0<B: Bus>(&mut self, b: &mut B) -> Res<()> {
        let op = self.ir;
        let (mode, y) = (op >> 3 & 7, (op & 7) as usize);
        let kind = op >> 9 & 7;
        if op & 0x100 != 0 {
            if mode == 1 {
                return self.movep(b);
            }
            let n = self.d[kind as usize];
            return self.bit(b, op >> 6 & 3, n);
        }
        if kind == 4 {
            let n = self.ext(b)? as u32;
            return self.bit(b, op >> 6 & 3, n);
        }
        let s = op >> 6 & 3;
        if s == 3 {
            return self.illegal(b);
        }
        let size = 1u32 << s;
        if kind == 7 {
            return self.illegal(b);
        }
        if op & 0x3F == 0x3C && matches!(kind, 0 | 1 | 5) && size < 4 {
            if size == 2 && !self.s {
                return self.privileged(b);
            }
            let v = self.ext(b)?;
            b.idle(8);
            let now = if size == 1 { self.ccr() } else { self.sr() };
            let r = match kind {
                0 => now | v,
                1 => now & v,
                _ => now ^ v,
            };
            if size == 1 {
                self.set_ccr(r);
            } else {
                self.set_sr(r);
            }
            // What was read ahead is read again.
            self.irc = self.fetch(b, self.pc.wrapping_add(2))?;
            return self.prefetch(b);
        }
        if !self.allowed(0x1FD) {
            return self.illegal(b);
        }
        let v = if size == 4 { self.ext32(b)? } else { self.ext(b)? as u32 & mask(size) };
        let (at, d) = self.operand(b, mode, y, size)?;
        let long = size == 4 && matches!(at, At::D(_));
        let r = match kind {
            0 => d | v,
            1 => d & v,
            2 => self.sub(v, d, size),
            3 => self.add(v, d, size),
            5 => d ^ v,
            _ => {
                self.compare(v, d, size);
                self.prefetch(b)?;
                if long {
                    b.idle(2);
                }
                return Ok(());
            }
        };
        if matches!(kind, 0 | 1 | 5) {
            self.logic(r, size);
        }
        self.finish(b, at, size, r)?;
        if long {
            b.idle(4);
        }
        Ok(())
    }

    /// BTST, BCHG, BCLR and BSET.
    fn bit<B: Bus>(&mut self, b: &mut B, kind: u16, n: u32) -> Res<()> {
        let (mode, y) = (self.ir >> 3 & 7, (self.ir & 7) as usize);
        let dynamic = self.ir & 0x100 != 0;
        let modes = match (kind, dynamic) {
            (0, true) => 0xFFD,
            (0, false) => 0x7FD,
            _ => 0x1FD,
        };
        if !self.allowed(modes) {
            return self.illegal(b);
        }
        if mode == 0 {
            let bit = 1u32 << (n & 31);
            let v = self.d[y];
            self.z = v & bit == 0;
            self.prefetch(b)?;
            let high = (n & 31 > 15) as u32 * 2;
            match kind {
                0 => b.idle(2),
                1 => {
                    b.idle(2 + high);
                    self.d[y] = v ^ bit;
                }
                2 => {
                    b.idle(4 + high);
                    self.d[y] = v & !bit;
                }
                _ => {
                    b.idle(2 + high);
                    self.d[y] = v | bit;
                }
            }
            return Ok(());
        }
        let bit = 1u32 << (n & 7);
        let (at, v) = self.operand(b, mode, y, 1)?;
        self.z = v & bit == 0;
        if kind == 0 {
            self.prefetch(b)?;
            if at == At::Immediate {
                b.idle(2);
            }
            return Ok(());
        }
        let r = match kind {
            1 => v ^ bit,
            2 => v & !bit,
            _ => v | bit,
        };
        self.finish(b, at, 1, r)
    }

    fn movep<B: Bus>(&mut self, b: &mut B) -> Res<()> {
        let op = self.ir;
        let (x, y) = ((op >> 9 & 7) as usize, (op & 7) as usize);
        let a = self.a[y].wrapping_add(self.ext(b)? as i16 as u32);
        let n = if op & 0x40 != 0 { 4 } else { 2 };
        if op & 0x80 != 0 {
            for i in 0..n {
                self.write(b, a.wrapping_add(i * 2), 1, self.d[x] >> (8 * (n - 1 - i)) & 0xFF)?;
            }
        } else {
            let mut v = 0;
            for i in 0..n {
                v = v << 8 | self.read(b, a.wrapping_add(i * 2), 1)?;
            }
            self.set_d(x, n, v);
        }
        self.prefetch(b)
    }

    // MARK: 4xxx

    fn group_4<B: Bus>(&mut self, b: &mut B) -> Res<()> {
        let op = self.ir;
        let (mode, y) = (op >> 3 & 7, (op & 7) as usize);
        let x = (op >> 9 & 7) as usize;
        if op & 0x1C0 == 0x1C0 {
            // LEA
            if !self.allowed(0x7E4) {
                return self.illegal(b);
            }
            let a = self.address(b, mode, y, 4)?;
            if mode == 6 || mode == 7 && y == 3 {
                b.idle(2);
            }
            self.a[x] = a;
            return self.prefetch(b);
        }
        if op & 0x140 == 0x100 {
            // CHK
            let size = 2;
            if op & 0x80 == 0 || !self.allowed(0xFFD) {
                return self.illegal(b);
            }
            let s = extend(self.source(b, size)?, size) as i32;
            let d = extend(self.d[x], size) as i32;
            self.z = d == 0;
            (self.v, self.c) = (false, false);
            self.n = d < 0;
            if d > s {
                b.idle(8);
                self.pc = self.pc.wrapping_add(2);
                return self.trap(b, 6);
            }
            b.idle(6);
            if d < 0 {
                b.idle(if d - s < -0x8000 { 2 } else { 4 });
                self.pc = self.pc.wrapping_add(2);
                return self.trap(b, 6);
            }
            self.prefetch(b)?;
            return Ok(());
        }
        if op & 0x100 != 0 {
            return self.illegal(b);
        }
        let size = 1u32 << (op >> 6 & 3);
        match op >> 8 & 15 {
            0 | 2 | 4 | 6 if op >> 6 & 3 != 3 => {
                // NEGX, CLR, NEG and NOT
                if !self.allowed(0x1FD) {
                    return self.illegal(b);
                }
                let kind = op >> 9 & 3;
                let (at, d) = self.operand(b, mode, y, size)?;
                let r = match kind {
                    0 => self.subx(d, 0, size),
                    1 => 0,
                    2 => self.sub(d, 0, size),
                    _ => !d & mask(size),
                };
                if kind & 1 != 0 {
                    self.logic(r, size);
                }
                self.finish(b, at, size, r)?;
                if size == 4 && matches!(at, At::D(_)) {
                    b.idle(2);
                }
                Ok(())
            }
            0 => {
                // MOVE from SR
                if !self.allowed(0x1FD) {
                    return self.illegal(b);
                }
                let v = self.sr() as u32;
                if mode == 0 {
                    self.prefetch(b)?;
                    b.idle(2);
                    self.set_d(y, 2, v);
                    return Ok(());
                }
                let at = self.operand(b, mode, y, 2)?.0;
                self.finish(b, at, 2, v)
            }
            4 | 6 => {
                // MOVE to CCR and to SR.
                if !self.allowed(0xFFD) {
                    return self.illegal(b);
                }
                let whole = op >> 8 & 15 == 6;
                if whole && !self.s {
                    return self.privileged(b);
                }
                let v = self.source(b, 2)? as u16;
                b.idle(4);
                if whole {
                    self.set_sr(v);
                } else {
                    self.set_ccr(v);
                }
                self.irc = self.fetch(b, self.pc.wrapping_add(2))?;
                self.prefetch(b)
            }
            8 => match op >> 6 & 3 {
                0 => {
                    // NBCD
                    if !self.allowed(0x1FD) {
                        return self.illegal(b);
                    }
                    let (at, d) = self.operand(b, mode, y, 1)?;
                    let r = self.sbcd(d, 0);
                    self.finish(b, at, 1, r)?;
                    if mode == 0 {
                        b.idle(2);
                    }
                    Ok(())
                }
                1 if mode == 0 => {
                    // SWAP
                    self.d[y] = self.d[y].rotate_left(16);
                    self.logic(self.d[y], 4);
                    self.prefetch(b)
                }
                1 if mode == 1 => self.illegal(b),
                1 => {
                    // PEA
                    if !self.allowed(0x7E4) {
                        return self.illegal(b);
                    }
                    let a = self.address(b, mode, y, 4)?;
                    if mode == 7 && y < 2 {
                        self.push32(b, a)?;
                        return self.prefetch(b);
                    }
                    if mode == 6 || mode == 7 && y == 3 {
                        b.idle(2);
                    }
                    self.prefetch(b)?;
                    self.push32(b, a)
                }
                s if mode == 0 => {
                    // EXT
                    if s == 2 {
                        self.set_d(y, 2, self.d[y] as u8 as i8 as u32);
                        self.logic(self.d[y], 2);
                    } else {
                        self.d[y] = self.d[y] as u16 as i16 as u32;
                        self.logic(self.d[y], 4);
                    }
                    self.prefetch(b)
                }
                _ => self.movem(b, false),
            },
            10 => {
                if op & 0xFF == 0xFC {
                    return self.illegal(b);
                }
                if op >> 6 & 3 == 3 {
                    // TAS
                    if !self.allowed(0x1FD) {
                        return self.illegal(b);
                    }
                    if mode == 0 {
                        let v = self.d[y];
                        self.logic(v, 1);
                        self.d[y] = v | 0x80;
                        return self.prefetch(b);
                    }
                    let a = self.address(b, mode, y, 1)?;
                    let v = self.read(b, a, 1)?;
                    self.logic(v, 1);
                    b.idle(2);
                    b.write_locked(a, v as u8 | 0x80);
                    return self.prefetch(b);
                }
                // TST
                if !self.allowed(0x1FD) || size == 1 && mode == 1 {
                    return self.illegal(b);
                }
                let v = self.source(b, size)?;
                self.logic(v, size);
                self.prefetch(b)
            }
            12 => match op >> 6 & 3 {
                2 | 3 => self.movem(b, true),
                _ => self.illegal(b),
            },
            14 => match op >> 6 & 3 {
                1 => self.group_4e(b),
                2 => {
                    // JSR
                    if !self.allowed(0x7E4) {
                        return self.illegal(b);
                    }
                    let (to, back) = self.jump_target(b)?;
                    if to & 1 != 0 {
                        self.slip = if mode == 2 { 2 } else { 4 };
                        return self.jump(b, to);
                    }
                    self.pc = to;
                    self.ir = self.fetch(b, to)?;
                    self.push32(b, back)?;
                    self.irc = self.fetch(b, to.wrapping_add(2))?;
                    Ok(())
                }
                3 => {
                    if !self.allowed(0x7E4) {
                        return self.illegal(b);
                    }
                    let (to, _) = self.jump_target(b)?;
                    self.slip = if op & 0x3F == 0x39 { 0 } else { 2 };
                    self.jump(b, to)
                }
                _ => self.illegal(b),
            },
            _ => self.illegal(b),
        }
    }

    /// Where JMP or JSR goes, and what's after it. The words after it aren't fetched.
    fn jump_target<B: Bus>(&mut self, b: &mut B) -> Res<(u32, u32)> {
        let (mode, y) = (self.ir >> 3 & 7, (self.ir & 7) as usize);
        let after = self.pc.wrapping_add(4);
        Ok(match mode {
            2 => (self.a[y], self.pc.wrapping_add(2)),
            5 => {
                b.idle(2);
                (self.a[y].wrapping_add(self.irc as i16 as u32), after)
            }
            7 if y == 0 => {
                b.idle(2);
                (self.irc as i16 as u32, after)
            }
            7 if y == 1 => {
                let a = self.ext32_last(b)?;
                (a, self.pc.wrapping_add(4))
            }
            7 if y == 2 => {
                b.idle(2);
                (self.pc.wrapping_add(2).wrapping_add(self.irc as i16 as u32), after)
            }
            _ => {
                let base = if mode == 6 { self.a[y] } else { self.pc.wrapping_add(2) };
                b.idle(6);
                (self.index(base, self.irc), after)
            }
        })
    }
    fn ext32_last<B: Bus>(&mut self, b: &mut B) -> Res<u32> {
        let h = self.ext(b)? as u32;
        Ok(h << 16 | self.irc as u32)
    }

    fn link<B: Bus>(&mut self, b: &mut B, y: usize, d: u32) -> Res<()> {
        self.push32(b, self.a[y])?;
        self.a[y] = self.a[7];
        self.a[7] = self.a[7].wrapping_add(d);
        self.prefetch(b)
    }

    fn group_4e<B: Bus>(&mut self, b: &mut B) -> Res<()> {
        let op = self.ir;
        let y = (op & 7) as usize;
        match op >> 3 & 7 {
            0 | 1 => {
                b.idle(4);
                self.pc = self.pc.wrapping_add(2);
                self.exception(b, 32 + (op & 15) as u8, self.pc)
            }
            2 => {
                let d = self.ext(b)? as i16 as u32;
                self.link(b, y, d)
            }
            3 => {
                // UNLK
                let sp = self.a[y];
                self.slip = 4;
                let v = self.read(b, sp, 4)?;
                self.a[7] = sp.wrapping_add(4);
                self.a[y] = v;
                self.prefetch(b)
            }
            4 | 5 => {
                if !self.s {
                    return self.privileged(b);
                }
                if op & 8 != 0 {
                    self.a[y] = self.usp;
                } else {
                    self.usp = self.a[y];
                }
                self.prefetch(b)
            }
            6 => match y {
                0 => {
                    if !self.s {
                        return self.privileged(b);
                    }
                    b.reset();
                    b.idle(128);
                    self.prefetch(b)
                }
                1 => self.prefetch(b),
                2 => {
                    // STOP
                    if !self.s {
                        return self.privileged(b);
                    }
                    let v = self.irc;
                    self.set_sr(v);
                    self.stopped = true;
                    self.pc = self.pc.wrapping_add(4);
                    b.idle(4);
                    self.ipl = b.ipl();
                    Ok(())
                }
                3 => self.rte(b),
                5 => {
                    let to = self.read(b, self.a[7], 4)?;
                    self.a[7] = self.a[7].wrapping_add(4);
                    self.slip = 2;
                    self.jump(b, to)
                }
                6 => {
                    self.prefetch(b)?;
                    if self.v {
                        return self.trap(b, 7);
                    }
                    Ok(())
                }
                7 => {
                    // RTR
                    let sp = self.a[7];
                    let (ccr, to) = self.pull(b, sp)?;
                    self.a[7] = sp.wrapping_add(6);
                    self.set_ccr(ccr);
                    self.slip = 2;
                    self.jump(b, to)
                }
                _ => self.illegal(b),
            },
            _ => self.illegal(b),
        }
    }

    /// SR and PC off the stack.
    fn pull<B: Bus>(&mut self, b: &mut B, sp: u32) -> Res<(u16, u32)> {
        let sr = self.read(b, sp, 2)? as u16;
        let h = self.read(b, sp.wrapping_add(2), 2)?;
        Ok((sr, h << 16 | self.read(b, sp.wrapping_add(4), 2)?))
    }

    fn rte<B: Bus>(&mut self, b: &mut B) -> Res<()> {
        if !self.s {
            return self.privileged(b);
        }
        let sp = self.a[7];
        let (sr, to) = self.pull(b, sp)?;
        self.a[7] = sp.wrapping_add(6);
        self.set_sr(sr);
        self.slip = 2;
        self.jump(b, to)
    }

    fn movem<B: Bus>(&mut self, b: &mut B, load: bool) -> Res<()> {
        let op = self.ir;
        let (mode, y) = (op >> 3 & 7, (op & 7) as usize);
        if !self.allowed(if load { 0x7EC } else { 0x1F4 }) {
            return self.illegal(b);
        }
        let size = if op & 0x40 != 0 { 4 } else { 2 };
        let list = self.ext(b)?;
        if mode == 4 {
            // Backwards, from A7 to D0.
            let mut a = self.a[y];
            self.slip = 4;
            for i in 0..16 {
                if list >> i & 1 != 0 {
                    let r = 15 - i;
                    a = a.wrapping_sub(size);
                    let v = if r > 7 { self.a[r - 8] } else { self.d[r] };
                    if size == 4 {
                        self.write(b, a.wrapping_add(2), 2, v & 0xFFFF)?;
                        self.write(b, a, 2, v >> 16)?;
                    } else {
                        self.write(b, a, size, v & mask(size))?;
                    }
                }
            }
            self.a[y] = a;
            return self.prefetch(b);
        }
        let mut a = if mode == 3 { self.a[y] } else { self.address(b, mode, y, size)? };
        self.slip = 4;
        if !load {
            for r in 0..16 {
                if list >> r & 1 != 0 {
                    let v = if r > 7 { self.a[r - 8] } else { self.d[r] };
                    self.write(b, a, size, v & mask(size))?;
                    a = a.wrapping_add(size);
                }
            }
            return self.prefetch(b);
        }
        let fc = if mode == 7 && y >= 2 { self.program() } else { self.data() };
        for r in 0..16 {
            if list >> r & 1 != 0 {
                let v = extend(self.read_as(b, a, size, fc)?, size);
                if r > 7 {
                    self.a[r - 8] = v;
                } else {
                    self.d[r] = v;
                }
                a = a.wrapping_add(size);
            }
        }
        // It reads one more than it needs.
        self.read_as(b, a, 2, fc)?;
        if mode == 3 {
            self.a[y] = a;
        }
        self.prefetch(b)
    }

    fn divide_word<B: Bus>(&mut self, b: &mut B, signed: bool) -> Res<()> {
        if !self.allowed(0xFFD) {
            return self.illegal(b);
        }
        let x = (self.ir >> 9 & 7) as usize;
        let s = self.source(b, 2)?;
        let d = self.d[x];
        if s == 0 {
            b.idle(4);
            (self.n, self.z, self.v, self.c) = (false, false, false, false);
            self.prefetch(b)?;
            return self.trap(b, 5);
        }
        self.c = false;
        if signed {
            let v = s as u16 as i16 as i32;
            b.idle(divs_clocks(d as i32, v) - 4);
            let (q, r) = ((d as i32 as i64) / v as i64, (d as i32 as i64) % v as i64);
            if q != q as i16 as i64 {
                (self.v, self.n, self.z) = (true, true, false);
            } else {
                self.d[x] = (r as u32) << 16 | q as u32 & 0xFFFF;
                (self.v, self.n, self.z) = (false, q < 0, q == 0);
            }
        } else {
            b.idle(divu_clocks(d, s) - 4);
            let (q, r) = (d / s, d % s);
            if q > 0xFFFF {
                (self.v, self.n, self.z) = (true, true, false);
            } else {
                self.d[x] = r << 16 | q;
                (self.v, self.n, self.z) = (false, q & 0x8000 != 0, q == 0);
            }
        }
        self.prefetch(b)
    }

    // MARK: 5xxx: ADDQ, SUBQ, Scc, DBcc, TRAPcc

    fn group_5<B: Bus>(&mut self, b: &mut B) -> Res<()> {
        let op = self.ir;
        let (mode, y) = (op >> 3 & 7, (op & 7) as usize);
        if op >> 6 & 3 == 3 {
            let yes = self.condition(op >> 8);
            if mode == 1 {
                // DBcc
                let back = self.pc.wrapping_add(2);
                if yes {
                    b.idle(4);
                    self.ext(b)?;
                    return self.prefetch(b);
                }
                b.idle(2);
                let to = back.wrapping_add(self.irc as i16 as u32);
                let n = (self.d[y] as u16).wrapping_sub(1);
                if n != 0xFFFF {
                    self.slip = 4;
                    self.jump(b, to)?;
                    self.set_d(y, 2, n as u32);
                    return Ok(());
                }
                // It starts to go back before it knows not to.
                self.slip = 4;
                self.fetch(b, to)?;
                self.set_d(y, 2, n as u32);
                self.ext(b)?;
                return self.prefetch(b);
            }
            if !self.allowed(0x1FD) {
                return self.illegal(b);
            }
            let v = if yes { 0xFF } else { 0 };
            if mode == 0 {
                self.set_d(y, 1, v);
                self.prefetch(b)?;
                if yes {
                    b.idle(2);
                }
                return Ok(());
            }
            let at = self.operand(b, mode, y, 1)?.0;
            return self.finish(b, at, 1, v);
        }
        let size = 1u32 << (op >> 6 & 3);
        if !self.allowed(0x1FF) || size == 1 && mode == 1 {
            return self.illegal(b);
        }
        let q = match op >> 9 & 7 {
            0 => 8,
            q => q as u32,
        };
        let sub = op & 0x100 != 0;
        if mode == 1 {
            self.a[y] = if sub { self.a[y].wrapping_sub(q) } else { self.a[y].wrapping_add(q) };
            self.prefetch(b)?;
            b.idle(4);
            return Ok(());
        }
        let (at, d) = self.operand(b, mode, y, size)?;
        let r = if sub { self.sub(q, d, size) } else { self.add(q, d, size) };
        self.finish(b, at, size, r)?;
        if size == 4 && mode == 0 {
            b.idle(4);
        }
        Ok(())
    }

    fn branch<B: Bus>(&mut self, b: &mut B) -> Res<()> {
        let op = self.ir;
        let base = self.pc.wrapping_add(2);
        let short = op as u8;
        if op >> 8 & 15 == 1 {
            // BSR
            b.idle(2);
            let (d, back) = match short {
                0 => (self.irc as i16 as u32, base.wrapping_add(2)),
                s => (s as i8 as u32, base),
            };
            self.push32(b, back)?;
            self.pc = base.wrapping_add(d);
            return self.jump(b, self.pc);
        }
        if self.condition(op >> 8) {
            b.idle(2);
            let d = match short {
                0 => self.irc as i16 as u32,
                s => s as i8 as u32,
            };
            self.slip = 2;
            return self.jump(b, base.wrapping_add(d));
        }
        b.idle(4);
        if short == 0 {
            self.ext(b)?;
        }
        self.prefetch(b)
    }

    // MARK: Exxx: shifts

    fn shift<B: Bus>(&mut self, b: &mut B) -> Res<()> {
        let op = self.ir;
        if op >> 6 & 3 == 3 {
            if op & 0x800 != 0 {
                return self.illegal(b);
            }
            if !self.allowed(0x1FC) {
                return self.illegal(b);
            }
            let (at, d) = self.operand(b, op >> 3 & 7, (op & 7) as usize, 2)?;
            let r = self.shifted(op >> 9 & 3, op & 0x100 != 0, d, 1, 2);
            return self.finish(b, at, 2, r);
        }
        let y = (op & 7) as usize;
        let size = 1u32 << (op >> 6 & 3);
        let c = (op >> 9 & 7) as u32;
        let n = if op & 0x20 != 0 { self.d[c as usize] & 63 } else if c == 0 { 8 } else { c };
        let r = self.shifted(op >> 3 & 3, op & 0x100 != 0, self.d[y] & mask(size), n, size);
        self.prefetch(b)?;
        b.idle(if size == 4 { 4 } else { 2 } + 2 * n);
        self.set_d(y, size, r);
        Ok(())
    }

    fn shifted(&mut self, kind: u16, left: bool, d: u32, n: u32, size: u32) -> u32 {
        let bits = size * 8;
        let m = mask(size);
        self.v = false;
        let r = match kind {
            0 | 1 => {
                if n == 0 {
                    self.c = false;
                    d
                } else if left {
                    let r = if n < 32 { d << n & m } else { 0 };
                    self.c = n <= bits && d >> (bits - n) & 1 != 0;
                    self.x = self.c;
                    if kind == 0 {
                        // Whether the sign changed at any time.
                        let sign = if n >= bits - 1 { m } else { !(m >> (n + 1)) & m };
                        let s = d & sign;
                        self.v = if n >= bits { d != 0 } else { s != 0 && s != sign };
                    }
                    r
                } else if kind == 0 {
                    let v = extend(d, size) as i32;
                    let r = v >> n.min(31);
                    self.c = (v >> (n - 1).min(31)) & 1 != 0;
                    self.x = self.c;
                    r as u32 & m
                } else {
                    let r = if n < 32 { d >> n } else { 0 };
                    self.c = n <= bits && d >> (n - 1) & 1 != 0;
                    self.x = self.c;
                    r
                }
            }
            2 => {
                // Through X.
                let mut v = (self.x as u64) << bits | d as u64;
                let total = bits + 1;
                let k = n % total;
                if k > 0 {
                    let whole = (1u64 << total) - 1;
                    v = if left { (v << k | v >> (total - k)) & whole } else { (v >> k | v << (total - k)) & whole };
                }
                self.x = v >> bits & 1 != 0;
                self.c = self.x;
                v as u32 & m
            }
            _ => {
                let k = n % bits;
                let r = if k == 0 {
                    d
                } else if left {
                    (d << k | d >> (bits - k)) & m
                } else {
                    (d >> k | d << (bits - k)) & m
                };
                self.c = n != 0 && if left { r & 1 != 0 } else { r & top(size) != 0 };
                r
            }
        };
        self.n = r & top(size) != 0;
        self.z = r == 0;
        r
    }
}

/// How long DIVU takes, prefetch and all. (From Jorge Cwik's study of it.)
fn divu_clocks(d: u32, s: u32) -> u32 {
    if d >> 16 >= s {
        return 10;
    }
    let mut clocks = 38;
    let high = s << 16;
    let mut d = d;
    for _ in 0..15 {
        let was = d;
        d <<= 1;
        if was >> 31 != 0 {
            d = d.wrapping_sub(high);
        } else {
            clocks += 2;
            if d >= high {
                d -= high;
                clocks -= 1;
            }
        }
    }
    clocks * 2
}
fn divs_clocks(d: i32, s: i32) -> u32 {
    let mut clocks = 6 + (d < 0) as u32;
    let (ad, a) = (d.unsigned_abs(), s.unsigned_abs());
    if ad >> 16 >= a {
        return (clocks + 2) * 2;
    }
    let q = ad / a;
    clocks += 55;
    if s >= 0 {
        if d >= 0 { clocks -= 1 } else { clocks += 1 }
    }
    clocks += (0..15).filter(|i| q << i & 0x8000 == 0).count() as u32;
    clocks * 2
}
