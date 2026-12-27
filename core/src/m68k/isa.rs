//! The 68000's instructions as a table, which the disassembler reads one way
//! and the assembler the other.

use std::sync::OnceLock;

/// Addressing modes, as bits: Dn, An, (An), (An)+, -(An), d16(An), indexed, abs.w, abs.l, d16(pc), pc indexed, #.
pub const ALL: u16 = 0xFFF;
pub const DATA: u16 = 0xFFD;
pub const ALT: u16 = 0x1FF;
pub const DALT: u16 = 0x1FD;
pub const MALT: u16 = 0x1FC;
pub const CTL: u16 = 0x7E4;
pub const CALT: u16 = 0x1E4;
/// What BTST can test with a number: anything but An and #.
pub const TESTED: u16 = 0x7FD;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Arg {
    /// An address in the bottom six bits, of these modes.
    Ea(u16),
    /// The destination of a move, which has its halves the other way round.
    To,
    D0,
    D9,
    A0,
    A9,
    /// (An)+ and -(An), by where the register is.
    Post0,
    Post9,
    Pre0,
    Pre9,
    /// d16(An), always.
    Off0,
    /// As big as the instruction says; or a byte in a word; or a word.
    Imm,
    ImmB,
    ImmW,
    /// 1 to 8.
    Quick,
    /// A signed byte.
    Quick8,
    Vector4,
    Branch,
    Branch16,
    Sr,
    Ccr,
    Usp,
    /// Registers for MOVEM, in the word that follows.
    XList,
}
use Arg::*;

#[derive(Clone, Debug)]
pub struct Op {
    pub name: String,
    /// b, w or l; or a space if there's no saying.
    pub size: u8,
    pub word: u16,
    pub mask: u16,
    /// The word after, if there's always one.
    pub ext: Option<u16>,
    pub args: Vec<Arg>,
}

pub const CC: [&str; 16] = ["t", "f", "hi", "ls", "cc", "cs", "ne", "eq", "vc", "vs", "pl", "mi", "ge", "lt", "gt", "le"];

type Sizes = &'static [(u8, u16)];
const N: Sizes = &[(b' ', 0)];
const B: Sizes = &[(b'b', 0)];
const W: Sizes = &[(b'w', 0)];
const L: Sizes = &[(b'l', 0)];
const BWL: Sizes = &[(b'b', 0), (b'w', 0x40), (b'l', 0x80)];
const WL6: Sizes = &[(b'w', 0), (b'l', 0x40)];
const WL8: Sizes = &[(b'w', 0), (b'l', 0x100)];
const MOVE: Sizes = &[(b'b', 0x1000), (b'w', 0x3000), (b'l', 0x2000)];
const MOVEA: Sizes = &[(b'w', 0x3040), (b'l', 0x2040)];

fn build() -> Vec<Op> {
    let mut v: Vec<Op> = vec![];
    let mut put = |name: &str, sizes: Sizes, word: u16, ext: Option<u16>, args: &[Arg]| {
        for (size, bits) in sizes {
            let mut mask = 0xFFFF;
            for a in args {
                mask &= !match a {
                    Ea(_) => 0x3F,
                    To => 0xFC0,
                    D0 | A0 | Post0 | Pre0 | Off0 => 7,
                    D9 | A9 | Post9 | Pre9 | Quick => 0xE00,
                    Quick8 | Branch => 0xFF,
                    Vector4 => 15,
                    _ => 0,
                };
            }
            v.push(Op { name: name.into(), size: *size, word: word | bits, mask, ext, args: args.to_vec() });
        }
    };
    let x = Some(0);
    for (n, w) in [("ori", 0x0000), ("andi", 0x0200), ("eori", 0x0A00)] {
        put(n, B, w | 0x3C, None, &[Imm, Ccr]);
        put(n, W, w | 0x7C, None, &[Imm, Sr]);
        put(n, BWL, w, None, &[Imm, Ea(DALT)]);
    }
    put("subi", BWL, 0x0400, None, &[Imm, Ea(DALT)]);
    put("addi", BWL, 0x0600, None, &[Imm, Ea(DALT)]);
    put("cmpi", BWL, 0x0C00, None, &[Imm, Ea(DALT)]);
    put("movep", WL6, 0x0108, None, &[Off0, D9]);
    put("movep", WL6, 0x0188, None, &[D9, Off0]);
    for (i, n) in ["btst", "bchg", "bclr", "bset"].iter().enumerate() {
        let i = i as u16 * 0x40;
        put(n, N, 0x0100 | i, None, &[D9, Ea(if i == 0 { DATA } else { DALT })]);
        put(n, N, 0x0800 | i, None, &[ImmB, Ea(if i == 0 { TESTED } else { DALT })]);
    }
    put("movea", MOVEA, 0, None, &[Ea(ALL), A9]);
    put("move", MOVE, 0, None, &[Ea(ALL), To]);
    put("move", W, 0x40C0, None, &[Sr, Ea(DALT)]);
    put("move", W, 0x44C0, None, &[Ea(DATA), Ccr]);
    put("move", W, 0x46C0, None, &[Ea(DATA), Sr]);
    put("move", L, 0x4E60, None, &[A0, Usp]);
    put("move", L, 0x4E68, None, &[Usp, A0]);
    for (n, w) in [("negx", 0x4000), ("clr", 0x4200), ("neg", 0x4400), ("not", 0x4600), ("tst", 0x4A00)] {
        put(n, BWL, w, None, &[Ea(DALT)]);
    }
    put("illegal", N, 0x4AFC, None, &[]);
    put("tas", B, 0x4AC0, None, &[Ea(DALT)]);
    put("ext", W, 0x4880, None, &[D0]);
    put("ext", L, 0x48C0, None, &[D0]);
    put("nbcd", B, 0x4800, None, &[Ea(DALT)]);
    put("swap", W, 0x4840, None, &[D0]);
    put("pea", L, 0x4840, None, &[Ea(CTL)]);
    put("movem", WL6, 0x4880, x, &[XList, Ea(CALT | 0x10)]);
    put("movem", WL6, 0x4C80, x, &[Ea(CTL | 8), XList]);
    put("trap", N, 0x4E40, None, &[Vector4]);
    put("link", W, 0x4E50, None, &[A0, ImmW]);
    put("unlk", N, 0x4E58, None, &[A0]);
    for (n, w) in [("reset", 0x4E70), ("nop", 0x4E71), ("rte", 0x4E73), ("rts", 0x4E75), ("trapv", 0x4E76), ("rtr", 0x4E77)] {
        put(n, N, w, None, &[]);
    }
    put("stop", N, 0x4E72, None, &[ImmW]);
    put("jsr", N, 0x4E80, None, &[Ea(CTL)]);
    put("jmp", N, 0x4EC0, None, &[Ea(CTL)]);
    put("lea", L, 0x41C0, None, &[Ea(CTL), A9]);
    put("chk", W, 0x4180, None, &[Ea(DATA), D9]);
    for (i, c) in CC.iter().enumerate() {
        let i = (i as u16) << 8;
        put(&format!("db{c}"), W, 0x50C8 | i, None, &[D0, Branch16]);
        put(&format!("s{c}"), B, 0x50C0 | i, None, &[Ea(DALT)]);
        let b = match i >> 8 {
            0 => "bra".into(),
            1 => "bsr".into(),
            _ => format!("b{c}"),
        };
        put(&b, N, 0x6000 | i, None, &[Branch]);
    }
    put("addq", BWL, 0x5000, None, &[Quick, Ea(ALT)]);
    put("subq", BWL, 0x5100, None, &[Quick, Ea(ALT)]);
    put("moveq", L, 0x7000, None, &[Quick8, D9]);
    put("divu", W, 0x80C0, None, &[Ea(DATA), D9]);
    put("divs", W, 0x81C0, None, &[Ea(DATA), D9]);
    put("mulu", W, 0xC0C0, None, &[Ea(DATA), D9]);
    put("muls", W, 0xC1C0, None, &[Ea(DATA), D9]);
    for (n, w) in [("sbcd", 0x8100), ("abcd", 0xC100)] {
        put(n, B, w, None, &[D0, D9]);
        put(n, B, w | 8, None, &[Pre0, Pre9]);
    }
    for (n, w) in [("subx", 0x9100), ("addx", 0xD100)] {
        put(n, BWL, w, None, &[D0, D9]);
        put(n, BWL, w | 8, None, &[Pre0, Pre9]);
    }
    put("cmpm", BWL, 0xB108, None, &[Post0, Post9]);
    for (n, w) in [("suba", 0x90C0), ("cmpa", 0xB0C0), ("adda", 0xD0C0)] {
        put(n, WL8, w, None, &[Ea(ALL), A9]);
    }
    put("exg", L, 0xC140, None, &[D9, D0]);
    put("exg", L, 0xC148, None, &[A9, A0]);
    put("exg", L, 0xC188, None, &[D9, A0]);
    for (n, w, from) in [("or", 0x8000, DATA), ("sub", 0x9000, ALL), ("cmp", 0xB000, ALL), ("and", 0xC000, DATA), ("add", 0xD000, ALL)] {
        put(n, BWL, w, None, &[Ea(from), D9]);
        if n != "cmp" {
            put(n, BWL, w | 0x100, None, &[D9, Ea(MALT)]);
        }
    }
    put("eor", BWL, 0xB100, None, &[D9, Ea(DALT)]);
    for (i, n) in ["as", "ls", "rox", "ro"].iter().enumerate() {
        for (d, way) in ["r", "l"].iter().enumerate() {
            let (i, d) = (i as u16, (d as u16) << 8);
            let n = format!("{n}{way}");
            put(&n, BWL, 0xE000 | d | i << 3, None, &[Quick, D0]);
            put(&n, BWL, 0xE020 | d | i << 3, None, &[D9, D0]);
            put(&n, W, 0xE0C0 | d | i << 9, None, &[Ea(MALT)]);
        }
    }
    v
}

pub fn table() -> &'static [Op] {
    static T: OnceLock<Vec<Op>> = OnceLock::new();
    T.get_or_init(build)
}

/// Which mode the bottom six bits are, as a bit number.
pub fn mode(six: u16) -> Option<u32> {
    match (six >> 3 & 7, six & 7) {
        (7, r) if r > 4 => None,
        (7, r) => Some(7 + r as u32),
        (m, _) => Some(m as u32),
    }
}

/// What an opcode is: the first that fits, and any others that do (which the next word tells apart).
pub fn find(word: u16) -> &'static [u16] {
    static T: OnceLock<(Vec<(u32, u8)>, Vec<u16>)> = OnceLock::new();
    let (at, list) = T.get_or_init(|| {
        let t = table();
        let mut list = vec![];
        let mut at = Vec::with_capacity(65536);
        let mut by: Vec<Vec<u16>> = vec![vec![]; 16];
        for (i, o) in t.iter().enumerate() {
            by[o.word as usize >> 12].push(i as u16);
        }
        for w in 0..=0xFFFFu16 {
            let from = list.len();
            for &i in &by[w as usize >> 12] {
                let o = &t[i as usize];
                if w & o.mask != o.word {
                    continue;
                }
                let fits = o.args.iter().all(|a| match a {
                    Ea(m) => mode(w & 0x3F).is_some_and(|b| m >> b & 1 != 0 && !(b == 1 && o.size == b'b')),
                    To => mode(w >> 9 & 7 | w >> 3 & 0x38).is_some_and(|b| DALT >> b & 1 != 0),
                    Quick8 => w & 0x100 == 0,
                    _ => true,
                });
                if fits {
                    list.push(i);
                }
            }
            at.push((from as u32, (list.len() - from) as u8));
        }
        (at, list)
    });
    let (from, n) = at[word as usize];
    &list[from as usize..from as usize + n as usize]
}
