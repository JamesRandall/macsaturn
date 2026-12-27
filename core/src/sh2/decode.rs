//! Which instruction each of the 65,536 words is, and which registers it
//! uses, worked out once.

use std::sync::OnceLock;

#[derive(Clone, Copy, PartialEq, Debug)]
#[repr(u8)]
#[rustfmt::skip]
pub enum Op {
    Bad, Nop, MovRR, MovI, MovWPc, MovLPc, MovBS, MovWS, MovLS, MovBL, MovWL, MovLL, MovBM, MovWM, MovLM, MovBP, MovWP, MovLP, MovBS4, MovWS4, MovLS4, MovBL4, MovWL4, MovLL4,
    MovBS0, MovWS0, MovLS0, MovBL0, MovWL0, MovLL0, MovBSG, MovWSG, MovLSG, MovBLG, MovWLG, MovLLG, Mova, Movt, SwapB, SwapW, Xtrct,
    Add, AddI, Addc, Addv, CmpEqI, CmpEq, CmpHs, CmpGe, CmpHi, CmpGt, CmpPl, CmpPz, CmpStr, Div1, Div0s, Div0u, DmulS, DmulU, Dt, ExtsB, ExtsW, ExtuB, ExtuW, MacL, MacW, MulL, MulS, MulU,
    Neg, Negc, Sub, Subc, Subv, And, AndI, AndB, Not, Or, OrI, OrB, Tas, Tst, TstI, TstB, Xor, XorI, XorB,
    Rotl, Rotr, Rotcl, Rotcr, Shal, Shar, Shlr, Shll2, Shlr2, Shll8, Shlr8, Shll16, Shlr16,
    Bf, Bt, BfS, BtS, Bra, Bsr, Braf, Bsrf, Jmp, Jsr, Rts, Rte, Trapa,
    Clrmac, Clrt, Sett, Sleep, LdcSr, LdcGbr, LdcVbr, LdsMach, LdsMacl, LdsPr, StcSr, StcGbr, StcVbr, StsMach, StsMacl, StsPr,
    LdcSrP, LdcGbrP, LdcVbrP, LdsMachP, LdsMaclP, LdsPrP, StcSrM, StcGbrM, StcVbrM, StsMachM, StsMaclM, StsPrM,
}
use Op::*;

/// Which registers it reads: Rn, Rm and R0.
const N: u8 = 1;
const M: u8 = 2;
const Z: u8 = 4;

/// The instruction a word is, and what it reads.
pub fn decode(op: u16) -> (Op, u8) {
    let m = op >> 4 & 15;
    let low = op & 0xFF;
    match op >> 12 {
        0 => match op & 15 {
            2 if m < 3 => ([StcSr, StcGbr, StcVbr][m as usize], 0),
            3 if m == 0 => (Bsrf, N),
            3 if m == 2 => (Braf, N),
            4 => (MovBS0, N | M | Z),
            5 => (MovWS0, N | M | Z),
            6 => (MovLS0, N | M | Z),
            7 => (MulL, N | M),
            8 if op < 0x100 && m < 3 => ([Clrt, Sett, Clrmac][m as usize], 0),
            9 if op < 0x100 && m < 2 => ([Nop, Div0u][m as usize], 0),
            9 if m == 2 => (Movt, 0),
            10 if m < 3 => ([StsMach, StsMacl, StsPr][m as usize], 0),
            11 if op < 0x100 && m < 3 => ([Rts, Sleep, Rte][m as usize], 0),
            12 => (MovBL0, M | Z),
            13 => (MovWL0, M | Z),
            14 => (MovLL0, M | Z),
            15 => (MacL, N | M),
            _ => (Bad, 0),
        },
        1 => (MovLS4, N | M),
        2 => ([MovBS, MovWS, MovLS, Bad, MovBM, MovWM, MovLM, Div0s, Tst, And, Xor, Or, CmpStr, Xtrct, MulU, MulS][(op & 15) as usize], N | M),
        3 => ([CmpEq, Bad, CmpHs, CmpGe, Div1, DmulU, CmpHi, CmpGt, Sub, Bad, Subc, Subv, Add, DmulS, Addc, Addv][(op & 15) as usize], N | M),
        4 => {
            let o = match low {
                0x00 => Shal, 0x01 => Shlr, 0x02 => StsMachM, 0x03 => StcSrM, 0x04 => Rotl, 0x05 => Rotr, 0x06 => LdsMachP, 0x07 => LdcSrP, 0x08 => Shll2, 0x09 => Shlr2, 0x0A => LdsMach, 0x0B => Jsr, 0x0E => LdcSr,
                0x10 => Dt, 0x11 => CmpPz, 0x12 => StsMaclM, 0x13 => StcGbrM, 0x15 => CmpPl, 0x16 => LdsMaclP, 0x17 => LdcGbrP, 0x18 => Shll8, 0x19 => Shlr8, 0x1A => LdsMacl, 0x1B => Tas, 0x1E => LdcGbr,
                0x20 => Shal, 0x21 => Shar, 0x22 => StsPrM, 0x23 => StcVbrM, 0x24 => Rotcl, 0x25 => Rotcr, 0x26 => LdsPrP, 0x27 => LdcVbrP, 0x28 => Shll16, 0x29 => Shlr16, 0x2A => LdsPr, 0x2B => Jmp, 0x2E => LdcVbr,
                _ if op & 15 == 15 => return (MacW, N | M),
                _ => return (Bad, 0),
            };
            (o, N)
        }
        5 => (MovLL4, M),
        6 => ([MovBL, MovWL, MovLL, MovRR, MovBP, MovWP, MovLP, Not, SwapB, SwapW, Negc, Neg, ExtuB, ExtuW, ExtsB, ExtsW][(op & 15) as usize], M),
        7 => (AddI, N),
        8 => match op >> 8 & 15 {
            0 => (MovBS4, M | Z),
            1 => (MovWS4, M | Z),
            4 => (MovBL4, M),
            5 => (MovWL4, M),
            8 => (CmpEqI, Z),
            9 => (Bt, 0),
            11 => (Bf, 0),
            13 => (BtS, 0),
            15 => (BfS, 0),
            _ => (Bad, 0),
        },
        9 => (MovWPc, 0),
        10 => (Bra, 0),
        11 => (Bsr, 0),
        12 => ([MovBSG, MovWSG, MovLSG, Trapa, MovBLG, MovWLG, MovLLG, Mova, TstI, AndI, XorI, OrI, TstB, AndB, XorB, OrB][(op >> 8 & 15) as usize], if matches!(op >> 8 & 15, 3..=7) { 0 } else { Z }),
        13 => (MovLPc, 0),
        14 => (MovI, 0),
        _ => (Bad, 0),
    }
}

/// For each word, its `Op` in the bottom byte, and the registers it reads as bits in the top half.
#[inline(always)]
pub fn table() -> &'static [u32; 65536] {
    static TABLE: OnceLock<Box<[u32; 65536]>> = OnceLock::new();
    TABLE.get_or_init(|| {
        let v: Vec<u32> = (0..=0xFFFFu16).map(|w| {
            let (op, uses) = decode(w);
            let mut r = 0;
            if uses & N != 0 { r |= 1 << (w >> 8 & 15) }
            if uses & M != 0 { r |= 1 << (w >> 4 & 15) }
            if uses & Z != 0 { r |= 1 }
            (r as u32) << 16 | op as u32
        }).collect();
        v.into_boxed_slice().try_into().unwrap()
    })
}
