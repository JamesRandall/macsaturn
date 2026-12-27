//! The SH-2's instructions as a table, which the disassembler reads one way
//! and the assembler the other. What's in brackets is moved by as many bytes
//! as the number says for each one in the instruction.

use std::sync::OnceLock;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Arg {
    /// Rn and Rm.
    N,
    M,
    /// A register with a place of its own.
    Named(&'static str),
    /// A signed byte, and one that isn't.
    Imm,
    Bits,
    AtN,
    AtM,
    BeforeN,
    AfterN,
    AfterM,
    /// @(disp,Rn)
    DispN(u32),
    DispM(u32),
    /// @(R0,Rn)
    R0N,
    R0M,
    /// @(disp,GBR)
    Gbr(u32),
    R0Gbr,
    /// Somewhere ahead, to load from.
    Ahead(u32),
    Near,
    Far,
}
use Arg::*;

pub struct Row {
    pub name: &'static str,
    pub args: Vec<Arg>,
    pub word: u16,
    pub mask: u16,
}

#[rustfmt::skip]
const ROWS: &[&str] = &[
    "mov Rm,Rn 0110nnnnmmmm0011", "mov #i,Rn 1110nnnniiiiiiii",
    "mov.w pc2,Rn 1001nnnndddddddd", "mov.l pc4,Rn 1101nnnndddddddd", "mova pc4,R0 11000111dddddddd",
    "mov.b Rm,@Rn 0010nnnnmmmm0000", "mov.w Rm,@Rn 0010nnnnmmmm0001", "mov.l Rm,@Rn 0010nnnnmmmm0010",
    "mov.b @Rm,Rn 0110nnnnmmmm0000", "mov.w @Rm,Rn 0110nnnnmmmm0001", "mov.l @Rm,Rn 0110nnnnmmmm0010",
    "mov.b Rm,@-Rn 0010nnnnmmmm0100", "mov.w Rm,@-Rn 0010nnnnmmmm0101", "mov.l Rm,@-Rn 0010nnnnmmmm0110",
    "mov.b @Rm+,Rn 0110nnnnmmmm0100", "mov.w @Rm+,Rn 0110nnnnmmmm0101", "mov.l @Rm+,Rn 0110nnnnmmmm0110",
    "mov.b R0,@(1,Rm) 10000000mmmmdddd", "mov.w R0,@(2,Rm) 10000001mmmmdddd", "mov.l Rm,@(4,Rn) 0001nnnnmmmmdddd",
    "mov.b @(1,Rm),R0 10000100mmmmdddd", "mov.w @(2,Rm),R0 10000101mmmmdddd", "mov.l @(4,Rm),Rn 0101nnnnmmmmdddd",
    "mov.b Rm,@(R0,Rn) 0000nnnnmmmm0100", "mov.w Rm,@(R0,Rn) 0000nnnnmmmm0101", "mov.l Rm,@(R0,Rn) 0000nnnnmmmm0110",
    "mov.b @(R0,Rm),Rn 0000nnnnmmmm1100", "mov.w @(R0,Rm),Rn 0000nnnnmmmm1101", "mov.l @(R0,Rm),Rn 0000nnnnmmmm1110",
    "mov.b R0,@(1,GBR) 11000000dddddddd", "mov.w R0,@(2,GBR) 11000001dddddddd", "mov.l R0,@(4,GBR) 11000010dddddddd",
    "mov.b @(1,GBR),R0 11000100dddddddd", "mov.w @(2,GBR),R0 11000101dddddddd", "mov.l @(4,GBR),R0 11000110dddddddd",
    "movt Rn 0000nnnn00101001", "swap.b Rm,Rn 0110nnnnmmmm1000", "swap.w Rm,Rn 0110nnnnmmmm1001", "xtrct Rm,Rn 0010nnnnmmmm1101",
    "add Rm,Rn 0011nnnnmmmm1100", "add #i,Rn 0111nnnniiiiiiii", "addc Rm,Rn 0011nnnnmmmm1110", "addv Rm,Rn 0011nnnnmmmm1111",
    "cmp/eq #i,R0 10001000iiiiiiii", "cmp/eq Rm,Rn 0011nnnnmmmm0000", "cmp/hs Rm,Rn 0011nnnnmmmm0010", "cmp/ge Rm,Rn 0011nnnnmmmm0011", "cmp/hi Rm,Rn 0011nnnnmmmm0110", "cmp/gt Rm,Rn 0011nnnnmmmm0111",
    "cmp/pl Rn 0100nnnn00010101", "cmp/pz Rn 0100nnnn00010001", "cmp/str Rm,Rn 0010nnnnmmmm1100",
    "div1 Rm,Rn 0011nnnnmmmm0100", "div0s Rm,Rn 0010nnnnmmmm0111", "div0u 0000000000011001",
    "dmuls.l Rm,Rn 0011nnnnmmmm1101", "dmulu.l Rm,Rn 0011nnnnmmmm0101", "dt Rn 0100nnnn00010000",
    "exts.b Rm,Rn 0110nnnnmmmm1110", "exts.w Rm,Rn 0110nnnnmmmm1111", "extu.b Rm,Rn 0110nnnnmmmm1100", "extu.w Rm,Rn 0110nnnnmmmm1101",
    "mac.l @Rm+,@Rn+ 0000nnnnmmmm1111", "mac.w @Rm+,@Rn+ 0100nnnnmmmm1111", "mul.l Rm,Rn 0000nnnnmmmm0111", "muls.w Rm,Rn 0010nnnnmmmm1111", "mulu.w Rm,Rn 0010nnnnmmmm1110",
    "neg Rm,Rn 0110nnnnmmmm1011", "negc Rm,Rn 0110nnnnmmmm1010", "sub Rm,Rn 0011nnnnmmmm1000", "subc Rm,Rn 0011nnnnmmmm1010", "subv Rm,Rn 0011nnnnmmmm1011",
    "and Rm,Rn 0010nnnnmmmm1001", "and #u,R0 11001001iiiiiiii", "and.b #u,@(R0,GBR) 11001101iiiiiiii", "not Rm,Rn 0110nnnnmmmm0111",
    "or Rm,Rn 0010nnnnmmmm1011", "or #u,R0 11001011iiiiiiii", "or.b #u,@(R0,GBR) 11001111iiiiiiii", "tas.b @Rn 0100nnnn00011011",
    "tst Rm,Rn 0010nnnnmmmm1000", "tst #u,R0 11001000iiiiiiii", "tst.b #u,@(R0,GBR) 11001100iiiiiiii",
    "xor Rm,Rn 0010nnnnmmmm1010", "xor #u,R0 11001010iiiiiiii", "xor.b #u,@(R0,GBR) 11001110iiiiiiii",
    "rotl Rn 0100nnnn00000100", "rotr Rn 0100nnnn00000101", "rotcl Rn 0100nnnn00100100", "rotcr Rn 0100nnnn00100101", "shal Rn 0100nnnn00100000", "shar Rn 0100nnnn00100001", "shll Rn 0100nnnn00000000", "shlr Rn 0100nnnn00000001",
    "shll2 Rn 0100nnnn00001000", "shlr2 Rn 0100nnnn00001001", "shll8 Rn 0100nnnn00011000", "shlr8 Rn 0100nnnn00011001", "shll16 Rn 0100nnnn00101000", "shlr16 Rn 0100nnnn00101001",
    "bf near 10001011dddddddd", "bf/s near 10001111dddddddd", "bt near 10001001dddddddd", "bt/s near 10001101dddddddd", "bra far 1010dddddddddddd", "bsr far 1011dddddddddddd",
    "braf Rn 0000nnnn00100011", "bsrf Rn 0000nnnn00000011", "jmp @Rn 0100nnnn00101011", "jsr @Rn 0100nnnn00001011", "rts 0000000000001011", "rte 0000000000101011", "trapa #u 11000011iiiiiiii",
    "clrmac 0000000000101000", "clrt 0000000000001000", "sett 0000000000011000", "nop 0000000000001001", "sleep 0000000000011011",
    "ldc Rn,SR 0100nnnn00001110", "ldc Rn,GBR 0100nnnn00011110", "ldc Rn,VBR 0100nnnn00101110", "ldc.l @Rn+,SR 0100nnnn00000111", "ldc.l @Rn+,GBR 0100nnnn00010111", "ldc.l @Rn+,VBR 0100nnnn00100111",
    "lds Rn,MACH 0100nnnn00001010", "lds Rn,MACL 0100nnnn00011010", "lds Rn,PR 0100nnnn00101010", "lds.l @Rn+,MACH 0100nnnn00000110", "lds.l @Rn+,MACL 0100nnnn00010110", "lds.l @Rn+,PR 0100nnnn00100110",
    "stc SR,Rn 0000nnnn00000010", "stc GBR,Rn 0000nnnn00010010", "stc VBR,Rn 0000nnnn00100010", "stc.l SR,@-Rn 0100nnnn00000011", "stc.l GBR,@-Rn 0100nnnn00010011", "stc.l VBR,@-Rn 0100nnnn00100011",
    "sts MACH,Rn 0000nnnn00001010", "sts MACL,Rn 0000nnnn00011010", "sts PR,Rn 0000nnnn00101010", "sts.l MACH,@-Rn 0100nnnn00000010", "sts.l MACL,@-Rn 0100nnnn00010010", "sts.l PR,@-Rn 0100nnnn00100010",
    // Other ways of writing some of them.
    "bf.s near 10001111dddddddd", "bt.s near 10001101dddddddd", "mulu Rm,Rn 0010nnnnmmmm1110", "muls Rm,Rn 0010nnnnmmmm1111", "tas @Rn 0100nnnn00011011",
];

pub fn rows() -> &'static [Row] {
    static TABLE: OnceLock<Vec<Row>> = OnceLock::new();
    TABLE.get_or_init(|| ROWS.iter().map(|r| {
        let w: Vec<&'static str> = r.split(' ').collect();
        let args = if w.len() == 3 { crate::asm::split(w[1]) } else { vec![] };
        let args = args.into_iter().map(|a| match a {
            "Rn" => N, "Rm" => M, "#i" => Imm, "#u" => Bits, "@Rn" => AtN, "@Rm" => AtM, "@-Rn" => BeforeN, "@Rn+" => AfterN, "@Rm+" => AfterM,
            "@(4,Rn)" => DispN(4), "@(1,Rm)" => DispM(1), "@(2,Rm)" => DispM(2), "@(4,Rm)" => DispM(4), "@(R0,Rn)" => R0N, "@(R0,Rm)" => R0M,
            "@(1,GBR)" => Gbr(1), "@(2,GBR)" => Gbr(2), "@(4,GBR)" => Gbr(4), "@(R0,GBR)" => R0Gbr, "pc2" => Ahead(2), "pc4" => Ahead(4), "near" => Near, "far" => Far,
            r => Named(r),
        }).collect();
        let bits = w[w.len() - 1];
        let pick = |f: fn(u8) -> bool| bits.bytes().fold(0u16, |v, b| v << 1 | f(b) as u16);
        Row { name: w[0], args, word: pick(|b| b == b'1'), mask: pick(|b| b == b'0' || b == b'1') }
    }).collect())
}
