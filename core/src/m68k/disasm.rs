//! A disassembler for the 68000.

use super::isa::{self, Arg, CC};

#[derive(Clone, Debug, Default)]
pub struct Instruction {
    pub words: Vec<u16>,
    pub text: String,
    /// Where it jumps or branches to, if that's plain.
    pub target: Option<u32>,
    pub is_call: bool,
    /// It doesn't go on to what follows: a jump, or a return.
    pub ends: bool,
    /// An address it uses that's plain from the instruction alone, and how big a thing's there.
    pub address: Option<(u32, u8)>,
}
impl Instruction {
    pub fn length(&self) -> u32 {
        self.words.len() as u32 * 2
    }
}

struct Reader<'a> {
    pc: u32,
    words: Vec<u16>,
    peek: &'a dyn Fn(u32) -> u16,
    name: &'a dyn Fn(u32) -> Option<String>,
    out: Instruction,
    /// It turned out not to be an instruction after all.
    bad: bool,
}

pub fn hex(v: u32) -> String {
    if v < 10 { v.to_string() } else { format!("${v:x}") }
}
fn signed(v: i32) -> String {
    if v < 0 { format!("-{}", hex(v.unsigned_abs())) } else { hex(v as u32) }
}
fn reg(n: u16) -> String {
    format!("{}{}", if n & 8 != 0 { 'a' } else { 'd' }, n & 7)
}

/// MOVEM's registers from a mask with d0 at the bottom: `d0-d7/a0-a6`.
pub fn list(mask: u16) -> String {
    let mut out: Vec<String> = vec![];
    for half in 0..2 {
        let m = mask >> (8 * half) & 0xFF;
        let mut i = 0;
        while i < 8 {
            if m >> i & 1 == 0 {
                i += 1;
                continue;
            }
            let from = i;
            while i < 8 && m >> i & 1 != 0 {
                i += 1;
            }
            let (a, b) = (reg(from + 8 * half), reg(i - 1 + 8 * half));
            out.push(if a == b { a } else { format!("{a}-{b}") });
        }
    }
    if out.is_empty() { "#0".into() } else { out.join("/") }
}
impl Reader<'_> {
    fn next(&mut self) -> u16 {
        let v = (self.peek)(self.pc.wrapping_add(self.words.len() as u32 * 2));
        self.words.push(v);
        v
    }
    fn long(&mut self) -> u32 {
        (self.next() as u32) << 16 | self.next() as u32
    }
    fn here(&self) -> u32 {
        self.pc.wrapping_add(self.words.len() as u32 * 2)
    }
    fn place(&self, a: u32) -> String {
        (self.name)(a).unwrap_or_else(|| format!("${a:x}"))
    }

    fn immediate(&mut self, size: u8) -> String {
        match size {
            b'l' => {
                let v = self.long();
                // (Longs are often addresses.)
                match (self.name)(v).filter(|_| v > 0x400) {
                    Some(n) => format!("#{n}"),
                    None => format!("#{}", hex(v)),
                }
            }
            b'w' => {
                let v = self.next();
                format!("#{}", hex(v as u32))
            }
            _ => {
                let v = self.next();
                format!("#{}", hex(v as u32 & 0xFF))
            }
        }
    }

    /// An indexed address. `pc` is where the extension word is, if it's relative to that.
    fn indexed(&mut self, base: String, pc: Option<u32>) -> String {
        let x = self.next();
        if x & 0x700 != 0 {
            // (Later processors have more to say here. This one doesn't look.)
            self.bad = true;
        }
        let index = format!("{}.{}", reg(x >> 12), if x & 0x800 != 0 { 'l' } else { 'w' });
        let d = x as u8 as i8 as i32;
        let d = match pc.map(|p| self.place(p.wrapping_add(d as u32))) {
            Some(n) => format!("{n},"),
            None if d == 0 => String::new(),
            None => format!("{},", signed(d)),
        };
        format!("({d}{base},{index})")
    }

    fn ea(&mut self, six: u16, size: u8) -> String {
        let r = six & 7;
        match six >> 3 {
            0 => format!("d{r}"),
            1 => format!("a{r}"),
            2 => format!("(a{r})"),
            3 => format!("(a{r})+"),
            4 => format!("-(a{r})"),
            5 => {
                let d = self.next() as i16 as i32;
                format!("({},a{r})", signed(d))
            }
            6 => self.indexed(format!("a{r}"), None),
            _ => match r {
                0 => {
                    let a = self.next() as i16 as i32 as u32;
                    self.out.address = Some((a, size));
                    (self.name)(a).map_or(format!("(${:x}).w", a), |n| format!("({n}).w"))
                }
                1 => {
                    let a = self.long();
                    self.out.address = Some((a, size));
                    self.place(a)
                }
                2 => {
                    let at = self.here();
                    let a = at.wrapping_add(self.next() as i16 as u32);
                    self.out.address = Some((a, size));
                    format!("({},pc)", self.place(a))
                }
                3 => {
                    let at = self.here();
                    self.indexed("pc".into(), Some(at))
                }
                4 => self.immediate(size),
                _ => {
                    self.bad = true;
                    String::new()
                }
            },
        }
    }
    fn branch(&mut self, a: u32) -> String {
        self.out.target = Some(a);
        self.place(a)
    }

    fn table(&mut self, op: u16) -> Option<String> {
        let found = isa::find(op);
        let table = isa::table();
        let o = &table[*found.first()? as usize];
        let ext = if o.ext.is_some() { self.next() } else { 0 };
        let mut parts: Vec<String> = vec![];
        let mut size = o.size;
        for a in &o.args {
            let nine = op >> 9 & 7;
            let zero = op & 7;
            let s = match a {
                Arg::Ea(_) => {
                    if self.words.len() == 1 && matches!(o.name.as_str(), "jsr" | "jmp") {
                        let was = self.out.address.take();
                        let t = self.ea(op & 0x3F, o.size);
                        self.out.target = self.out.address.take().map(|a| a.0);
                        self.out.address = was;
                        t
                    } else {
                        self.ea(op & 0x3F, o.size)
                    }
                }
                Arg::To => self.ea(op >> 9 & 7 | op >> 3 & 0x38, o.size),
                Arg::D0 => format!("d{zero}"),
                Arg::D9 => format!("d{nine}"),
                Arg::A0 => format!("a{zero}"),
                Arg::A9 => format!("a{nine}"),
                Arg::Post0 => format!("(a{zero})+"),
                Arg::Post9 => format!("(a{nine})+"),
                Arg::Pre0 => format!("-(a{zero})"),
                Arg::Pre9 => format!("-(a{nine})"),
                Arg::Off0 => self.ea(0x28 | zero, o.size),
                Arg::Imm => self.immediate(o.size),
                Arg::ImmB => self.immediate(b'b'),
                Arg::ImmW => {
                    let v = self.next();
                    if o.name == "link" { format!("#{}", signed(v as i16 as i32)) } else { format!("#{}", hex(v as u32)) }
                }
                Arg::Quick => format!("#{}", if nine == 0 { 8 } else { nine }),
                Arg::Quick8 => format!("#{}", signed(op as u8 as i8 as i32)),
                Arg::Vector4 => format!("#{}", op & 15),
                Arg::Branch => {
                    let at = self.here();
                    let (d, z) = match op as u8 {
                        0 => (self.next() as i16 as i32, b'w'),
                        d => (d as i8 as i32, b's'),
                    };
                    size = z;
                    self.branch(at.wrapping_add(d as u32))
                }
                Arg::Branch16 => {
                    let at = self.here();
                    let d = self.next() as i16;
                    size = b' ';
                    self.branch(at.wrapping_add(d as u32))
                }
                Arg::Sr => "sr".into(),
                Arg::Ccr => "ccr".into(),
                Arg::Usp => "usp".into(),
                Arg::XList => list(if op >> 3 & 7 == 4 { ext.reverse_bits() } else { ext }),
            };
            parts.push(s);
        }
        let name = o.name.as_str();
        self.out.is_call = matches!(name, "jsr" | "bsr");
        self.out.ends = matches!(name, "jmp" | "bra" | "rts" | "rte" | "rtr");
        let name = if name == "dbf" { "dbra" } else { name };
        let plain = matches!(name, "lea" | "pea" | "moveq" | "swap" | "tas" | "nbcd" | "exg" | "abcd" | "sbcd") || name.starts_with('s') && CC.contains(&&name[1..]) || name == "link" && size == b'w' || name.starts_with("db");
        let mut t = if size == b' ' || plain { name.to_string() } else { format!("{name}.{}", size as char) };
        if !parts.is_empty() {
            t = format!("{t:<7} {}", parts.join(","));
        }
        Some(t)
    }
}

/// The instruction at an address, from what `peek` says is in memory.
pub fn disassemble(pc: u32, peek: &dyn Fn(u32) -> u16, name: &dyn Fn(u32) -> Option<String>) -> Instruction {
    let mut r = Reader { pc, words: vec![], peek, name, out: Instruction::default(), bad: false };
    let op = r.next();
    let t = r.table(op).filter(|_| !r.bad);
    let mut out = std::mem::take(&mut r.out);
    out.words = r.words;
    out.text = match t {
        Some(t) => t,
        None => {
            out.words.truncate(1);
            (out.target, out.is_call, out.ends, out.address) = (None, false, false, None);
            format!("dc.w    ${op:04x}")
        }
    };
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    fn dis(w: &[u16]) -> String {
        let i = disassemble(0x1000, &|a| w.get((a as usize - 0x1000) / 2).copied().unwrap_or(0), &|_| None);
        assert_eq!(i.words.len(), w.len(), "{} {w:x?}", i.text);
        i.text.split_whitespace().collect::<Vec<_>>().join(" ")
    }
    #[test]
    fn disassembles() {
        for (w, t) in [
            (&[0x2018u16][..], "move.l (a0)+,d0"), (&[0x33FC, 0x0EEE, 0x00C0, 0x0000], "move.w #$eee,$c00000"), (&[0x48E7, 0xFFFE], "movem.l d0-d7/a0-a6,-(a7)"), (&[0x4CDF, 0x7FFF], "movem.l (a7)+,d0-d7/a0-a6"),
            (&[0x66FC], "bne.s $ffe"), (&[0x6100, 0x0010], "bsr.w $1012"), (&[0x51C8, 0xFFFE], "dbra d0,$1000"), (&[0x4EAE, 0xFDD8], "jsr (-$228,a6)"), (&[0x7000 | 0xFF], "moveq #-1,d0"),
            (&[0x41FA, 0x0008], "lea ($100a,pc),a0"), (&[0x2030, 0x0804], "move.l (4,a0,d0.l),d0"), (&[0xE388], "lsl.l #1,d0"), (&[0xC141], "exg d0,d1"), (&[0x4AFC], "illegal"), (&[0x4E72, 0x2000], "stop #$2000"),
            (&[0x0838, 6, 0x4001], "btst #6,($4001).w"), (&[0x57C0], "seq d0"), (&[0x4E75], "rts"), (&[0xB308], "cmpm.b (a0)+,(a1)+"), (&[0x4E7B], "dc.w $4e7b"), (&[0x2030, 0], "move.l (a0,d0.w),d0"),
        ] {
            assert_eq!(dis(w), t);
        }
    }
}
