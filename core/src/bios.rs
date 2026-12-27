//! Our own BIOS, which is SH-2 source assembled when it's first wanted, and
//! the parts of its work that are done out here instead: the backup memory's
//! library.

use crate::asm::{self, Program};
use crate::backup;
use crate::bus::{BIOS, Bus, CartKind};
use crate::expr::Nothing;
use crate::smpc;
use std::sync::{Arc, OnceLock};

/// Something to run without a disc: what goes where in memory, and where to start.
#[derive(Default, Debug, PartialEq)]
pub struct Loaded {
    pub parts: Vec<(u32, Vec<u8>)>,
    pub start: u32,
}
pub type Held = Option<Arc<Loaded>>;

fn program() -> &'static Program {
    static P: OnceLock<Program> = OnceLock::new();
    P.get_or_init(|| asm::assemble(concat!(include_str!("bios.s"), include_str!("../../resources/programs/lib/font.s")), "bios.s", 0, false, &Nothing).unwrap_or_else(|e| panic!("The BIOS: {e}")))
}
pub fn rom() -> &'static [u8] {
    static ROM: OnceLock<Vec<u8>> = OnceLock::new();
    ROM.get_or_init(|| {
        let mut b = program().bytes().expect("The BIOS is too big.");
        b.resize(BIOS, 0);
        b
    })
}
/// What its parts are called, and where they are.
pub fn names() -> &'static [(String, u32)] {
    static NAMES: OnceLock<Vec<(String, u32)>> = OnceLock::new();
    NAMES.get_or_init(|| program().labels.iter().filter(|l| l.2 && l.1 < BIOS as u32).map(|l| (l.0.clone(), l.1)).collect())
}
pub fn address(name: &str) -> u32 {
    program().label(name).unwrap_or(0)
}

/// What someone's own is called.
pub fn name(b: &[u8]) -> String {
    let known = KNOWN.iter().find(|k| k.0 == crc(b));
    if let Some(k) = known {
        return k.1.into();
    }
    if valid(b) { "Unknown Saturn BIOS".into() } else { "Not a Saturn BIOS".into() }
}
/// Whether it could be one: the right size, and it starts as a processor needs it to.
pub fn valid(b: &[u8]) -> bool {
    let long = |a: usize| u32::from_be_bytes(b[a..a + 4].try_into().unwrap());
    b.len() == BIOS && long(0) & 0xDFF0_0001 == 0 && (0x0600_0000..=0x0610_0000).contains(&(long(4) & 0x1FFF_FFFF))
}
fn crc(b: &[u8]) -> u32 {
    let mut c = flate2::Crc::new();
    c.update(b);
    c.sum()
}
/// The ones there are, by their sums.
const KNOWN: [(u32, &str); 8] = [
    (0x2ABA_43C2, "Saturn BIOS 1.00 (Japan)"), (0x224B_752C, "Saturn BIOS 1.01 (Japan)"), (0xB3C6_3C25, "Saturn BIOS 1.003 (Japan)"), (0x4AFC_F0FA, "Saturn BIOS 1.00a (America and Europe)"), (0xF90F_0089, "Saturn BIOS 1.00 (America and Europe)"),
    (0x721E_1B60, "Hi-Saturn BIOS (Japan)"), (0x3408_DBF4, "Hi-Saturn BIOS (Japan)"), (0xE4D6_1811, "V-Saturn BIOS (Japan)"),
];

/// The BIOS's own calls out: which, and what's in its registers. Answers go in R0.
pub fn call(b: &mut Bus, op: u16, r: &mut [u32; 16], now: &mut u64) -> bool {
    let get = |b: &mut Bus, a: u32, n: u32| (0..n).map(|i| b.look(a.wrapping_add(i) & 0x7FF_FFFF).unwrap_or(0)).collect::<Vec<u8>>();
    let put = |b: &mut Bus, a: u32, d: &[u8]| d.iter().enumerate().for_each(|(i, v)| b.poke(a.wrapping_add(i as u32) & 0x7FF_FFFF, *v));
    let long = |b: &mut Bus, a: u32| u32::from_be_bytes(get(b, a, 4).try_into().unwrap());
    let name = |b: &mut Bus, a: u32| get(b, a, 11).into_iter().take_while(|c| *c != 0).map(|c| if (32..127).contains(&c) { c as char } else { '?' }).collect::<String>().trim_end().to_string();
    // (About as long as doing it a byte at a time would take.)
    *now += 2000;
    // Which memory: its own, or a cartridge's.
    let device = r[4];
    let there = device == 0 || device == 1 && b.cart_kind == CartKind::Backup;
    let mut memory = if !(0xF001..=0xF008).contains(&op) || !there { vec![] } else if device == 0 { std::mem::take(&mut b.backup) } else { std::mem::take(&mut b.cart) };
    let mut changed = false;
    let missing = if !there { Some(backup::NOTHING) } else if op != 0xF001 && !backup::formatted(&memory) { Some(backup::UNFORMATTED) } else { None };
    r[0] = match op {
        0xF001..=0xF008 if missing.is_some() => missing.unwrap(),
        0xF001 => {
            backup::format(&mut memory);
            changed = true;
            backup::OK
        }
        // How much room there is: for so much data, how many more saves there could be.
        0xF002 => {
            let (n, free) = (backup::block(&memory), backup::free(&memory));
            let more = free / backup::needed(&memory, r[5] as usize);
            for (i, v) in [memory.len(), memory.len() / n, n, free * n, free, more].into_iter().enumerate() {
                put(b, r[6] + i as u32 * 4, &(v as u32).to_be_bytes());
            }
            backup::OK
        }
        // Write: what it is, its data, and whether not to write over another.
        0xF003 => {
            let (n, date, size) = (name(b, r[5]), long(b, r[5] + 24), long(b, r[5] + 28));
            if r[7] != 0 && backup::list(&memory).iter().any(|s| s.name == n) {
                backup::FOUND
            } else {
                let mut raw = [0; 22];
                raw[..11].copy_from_slice(&get(b, r[5], 11));
                raw[11] = get(b, r[5] + 23, 1)[0];
                raw[12..].copy_from_slice(&get(b, r[5] + 12, 10));
                let data = get(b, r[6], size.min(1 << 20));
                changed = backup::write(&mut memory, &raw, date, &data);
                *now += size as u64 * 40;
                if changed { backup::OK } else { backup::FULL }
            }
        }
        0xF004 => match backup::read(&memory, &name(b, r[5])) {
            Some(d) => {
                put(b, r[6], &d);
                *now += d.len() as u64 * 40;
                backup::OK
            }
            None => backup::NOT_FOUND,
        },
        0xF005 => {
            changed = backup::delete(&mut memory, &name(b, r[5]));
            if changed { backup::OK } else { backup::NOT_FOUND }
        }
        // A list of those whose names start so: how many there are; or if there isn't room to say, less than nothing.
        0xF006 => {
            let n = name(b, r[5]);
            let found: Vec<_> = backup::list(&memory).into_iter().filter(|s| s.name.starts_with(&n)).collect();
            for (i, s) in found.iter().enumerate().take(r[6] as usize) {
                let at = s.blocks[0] as usize * backup::block(&memory) + 4;
                let mut d = [0u8; 36];
                d[..11].copy_from_slice(&memory[at..at + 11]);
                d[12..22].copy_from_slice(&memory[at + 12..at + 22]);
                d[23] = s.language;
                d[24..28].copy_from_slice(&s.date.to_be_bytes());
                d[28..32].copy_from_slice(&s.size.to_be_bytes());
                d[32..34].copy_from_slice(&(s.blocks.len() as u16).to_be_bytes());
                put(b, r[7] + i as u32 * 36, &d);
            }
            if found.len() > r[6] as usize { (found.len() as u32).wrapping_neg() } else { found.len() as u32 }
        }
        0xF007 => match backup::read(&memory, &name(b, r[5])) {
            Some(d) => if get(b, r[6], d.len() as u32) == d { backup::OK } else { backup::NO_MATCH },
            None => backup::NOT_FOUND,
        },
        // A date taken apart, and put together: minutes since 1980.
        0xF009 => {
            let [y, m, d, w, h, min, _] = smpc::date(315_532_800 + r[4] as u64 * 60);
            put(b, r[5], &[(y - 1980) as u8, m as u8, d as u8, h as u8, min as u8, w as u8]);
            0
        }
        0xF00A => {
            let d = get(b, r[4], 6);
            ((smpc::seconds(1980 + d[0] as u32, d[1].clamp(1, 12) as u32, d[2] as u32, d[3] as u32, d[4] as u32, 0).max(315_532_800) - 315_532_800) / 60) as u32
        }
        // Is there a program to start, without a disc? If so it's put in memory here.
        0xF010 => match b.program.clone() {
            Some(p) => {
                for (at, d) in &p.parts {
                    put(b, *at, d);
                }
                p.start
            }
            None => 0,
        },
        // How long to show the first screen for, in frames.
        0xF011 => if b.hurry { 1 } else { 130 },
        _ => return false,
    };
    if !memory.is_empty() {
        if device == 0 {
            b.backup = memory;
            b.backup_writes += changed as u64;
        } else {
            b.cart = memory;
            b.cart_writes += changed as u64;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    #[test]
    fn it_assembles() {
        assert_eq!(super::rom().len(), super::BIOS);
    }
}
