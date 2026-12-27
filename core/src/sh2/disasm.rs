//! A disassembler for the SH-2.

use super::isa::{Arg, rows};
use std::sync::OnceLock;

#[derive(Clone, Debug, Default)]
pub struct Instruction {
    pub word: u16,
    pub text: String,
    /// Where it branches to, if that's plain.
    pub target: Option<u32>,
    pub is_call: bool,
    /// It doesn't go on to what follows (the one in its delay slot apart).
    pub ends: bool,
    pub slot: bool,
    /// What it loads from somewhere that's plain: where, and how big.
    pub address: Option<(u32, u8)>,
}

pub fn signed(v: i32) -> String {
    if v.abs() < 10 { v.to_string() } else if v < 0 { format!("-0x{:X}", v.unsigned_abs()) } else { format!("0x{v:X}") }
}

/// Which row each word is, in the table: 255 for none.
fn which(op: u16) -> Option<&'static super::isa::Row> {
    static TABLE: OnceLock<Vec<u8>> = OnceLock::new();
    let t = TABLE.get_or_init(|| (0..=0xFFFFu16).map(|w| rows().iter().position(|r| w & r.mask == r.word).unwrap_or(255) as u8).collect());
    rows().get(t[op as usize] as usize)
}

/// One instruction. `name` gives an address its symbol, if it has one.
pub fn disassemble(op: u16, pc: u32, name: &dyn Fn(u32) -> Option<String>) -> Instruction {
    let mut out = Instruction { word: op, ..Default::default() };
    let Some(r) = which(op) else {
        out.text = format!("{:<8}0x{op:04X}", ".word");
        return out;
    };
    let (n, m) = (op >> 8 & 15, op >> 4 & 15);
    let base = r.name.split(['/', '.']).next().unwrap();
    out.is_call = matches!(base, "bsr" | "bsrf" | "jsr");
    out.ends = matches!(base, "bra" | "braf" | "jmp" | "rts" | "rte");
    out.slot = out.is_call || out.ends || matches!(r.name, "bf/s" | "bt/s");
    let place = |a: u32| name(a).unwrap_or_else(|| format!("0x{a:08X}"));
    let mut args = vec![];
    for a in &r.args {
        args.push(match *a {
            Arg::N => format!("r{n}"),
            Arg::M => format!("r{m}"),
            Arg::Named(r) => r.to_lowercase(),
            Arg::Imm => format!("#{}", signed(op as u8 as i8 as i32)),
            Arg::Bits => format!("#{}", signed((op & 255) as i32)),
            Arg::AtN => format!("@r{n}"),
            Arg::AtM => format!("@r{m}"),
            Arg::BeforeN => format!("@-r{n}"),
            Arg::AfterN => format!("@r{n}+"),
            Arg::AfterM => format!("@r{m}+"),
            Arg::DispN(k) => format!("@({},r{n})", signed(((op & 15) as u32 * k) as i32)),
            Arg::DispM(k) => format!("@({},r{m})", signed(((op & 15) as u32 * k) as i32)),
            Arg::R0N => format!("@(r0,r{n})"),
            Arg::R0M => format!("@(r0,r{m})"),
            Arg::Gbr(k) => format!("@({},gbr)", signed(((op & 255) as u32 * k) as i32)),
            Arg::R0Gbr => "@(r0,gbr)".into(),
            Arg::Ahead(k) => {
                let a = (pc.wrapping_add(4) & !(k - 1)).wrapping_add((op & 255) as u32 * k);
                if r.name != "mova" {
                    out.address = Some((a, k as u8));
                }
                place(a)
            }
            Arg::Near | Arg::Far => {
                let off = if *a == Arg::Near { (op as u8 as i8 as i32) << 1 } else { ((op as i32) << 20) >> 19 };
                let a = pc.wrapping_add(4).wrapping_add(off as u32);
                out.target = Some(a);
                place(a)
            }
        });
    }
    out.text = format!("{:<8}{}", r.name, args.join(",")).trim_end().into();
    out
}

/// What a load or store will use: the address, how big, and whether it writes. For watching, and for showing.
pub fn access(op: u16, r: &[u32; 16], gbr: u32) -> Option<(u32, u32, bool)> {
    let row = which(op)?;
    let size = match row.name.rsplit_once('.')?.1 { "b" => 1, "w" => 2, "l" => 4, _ => return None };
    let (n, m) = (r[(op >> 8 & 15) as usize], r[(op >> 4 & 15) as usize]);
    row.args.iter().enumerate().find_map(|(i, a)| {
        let at = match *a {
            Arg::AtN | Arg::AfterN => n,
            Arg::AtM | Arg::AfterM => m,
            Arg::BeforeN => n.wrapping_sub(size),
            Arg::DispN(k) => n.wrapping_add((op & 15) as u32 * k),
            Arg::DispM(k) => m.wrapping_add((op & 15) as u32 * k),
            Arg::R0N => n.wrapping_add(r[0]),
            Arg::R0M => m.wrapping_add(r[0]),
            Arg::Gbr(k) => gbr.wrapping_add((op & 255) as u32 * k),
            Arg::R0Gbr => gbr.wrapping_add(r[0]),
            _ => return None,
        };
        Some((at, size, i + 1 == row.args.len() && !row.name.starts_with("mac") && !row.name.starts_with("tst") && !row.name.starts_with("ld")))
    })
}
