//! The SH-2 against SingleStepTests' SH-4 cases, if they're to hand, for the
//! instructions the two have in common: SST_SH4 is the folder of
//! github.com/SingleStepTests/sh4's files. Each case is four instructions,
//! with every register and everything read and written.

use saturn_core::sh2::{Bus, Sh2, decode};

/// What memory should be asked for, in order, and what it answers.
struct Script<'a> {
    pc: u32,
    ops: &'a [u32],
    reads: Vec<(u32, u64, u32)>,
    writes: Vec<(u32, u64, u32)>,
    read: usize,
    write: usize,
    bad: Vec<String>,
    fetching: bool,
}
impl Bus for Script<'_> {
    const FLAT: bool = true;
    fn read<const N: u32>(&mut self, a: u32, _: &mut u64) -> u32 {
        if self.fetching {
            self.fetching = false;
            let i = a.wrapping_sub(self.pc) / 2;
            return self.ops[if i < 4 { i as usize } else { 4 }];
        }
        let Some((want, v, size)) = self.reads.get(self.read).copied() else {
            self.bad.push(format!("an extra read at {a:X}"));
            return 0;
        };
        self.read += 1;
        if (want, size) != (a, N) {
            self.bad.push(format!("read {N} at {a:X}, not {size} at {want:X}"));
        }
        v as u32 & (u32::MAX >> (32 - N * 8))
    }
    fn write<const N: u32>(&mut self, a: u32, v: u32, _: &mut u64) {
        let v = v & (u32::MAX >> (32 - N * 8));
        let want = self.writes.get(self.write).copied();
        self.write += 1;
        if want.map(|w| (w.0, w.1 as u32 & (u32::MAX >> (32 - N * 8)), w.2)) != Some((a, v, N)) {
            self.bad.push(format!("wrote {v:X} ({N}) at {a:X}, not {want:X?}"));
        }
    }
    fn line(&mut self, _: u32, _: &mut u64) -> [u8; 16] {
        [0; 16]
    }
}

/// Files for what only the SH-4 has, or does differently.
fn shared(name: &str) -> bool {
    if !name.contains("_sz0_pr0") {
        return false;
    }
    let bits = &name[..16];
    // Any instruction with the letters filled in will do to ask our own decoder.
    let word = bits.bytes().fold(0u16, |v, b| v << 1 | (b == b'1') as u16);
    // (The suite says itself that the first four of these don't suit an SH-2; the next has a bigger status
    // register to show, and an SH-4 that's asleep still points at the instruction that sent it there.)
    let differs = ["0000000000011011", "0000000000101011", "0100nnnn00001110", "0100nnnn00000111", "0100mmmm00001110", "0100mmmm00000111", "11000011iiiiiiii", "0000nnnn00000010", "0100nnnn00000011"];
    !differs.contains(&bits) && decode(word).0 != saturn_core::sh2::Op::Bad
}

#[test]
fn single_steps() {
    let Ok(dir) = std::env::var("SST_SH4") else {
        eprintln!("SST_SH4 isn't set: skipped");
        return;
    };
    let mut files: Vec<_> = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()).filter(|p| p.extension().is_some_and(|e| e == "bin")).collect();
    files.sort();
    let all = files.len();
    files.retain(|p| shared(&p.file_name().unwrap().to_string_lossy()));
    let (mut cases, mut wrong) = (0, 0);
    for p in &files {
        let d = std::fs::read(p).unwrap();
        let w = |at: usize| u32::from_le_bytes(d[at..at + 4].try_into().unwrap());
        let (mut at, mut bad, mut total, mut example) = (0, 0, 0, String::new());
        while at < d.len() {
            let size = w(at) as usize;
            let mut p = at + 4;
            let mut state = || { let s: Vec<u32> = (0..69).map(|i| w(p + 8 + i * 4)).collect(); p += w(p) as usize; s };
            let (i, f) = (state(), state());
            let mut c = p + 12;
            let (mut reads, mut writes) = (vec![], vec![]);
            let q = |at: usize| w(at) as u64 | (w(at + 4) as u64) << 32;
            for _ in 0..4 {
                let acts = w(c);
                if acts & 1 != 0 { reads.push((w(c + 28), q(c + 32), w(c + 40))) }
                if acts & 2 != 0 { writes.push((w(c + 12), q(c + 16), w(c + 24))) }
                c += 44;
            }
            p += w(p) as usize;
            let ops: Vec<u32> = (0..5).map(|k| w(p + 8 + k * 4)).collect();
            at += size;
            total += 1;
            const NAMES: [&str; 6] = ["pc", "gbr", "sr", "macl", "mach", "pr"];
            const PLACE: [usize; 6] = [56, 57, 58, 64, 65, 66];
            let mut cpu = Sh2::new(false);
            cpu.r.copy_from_slice(&i[..16]);
            cpu.jump(i[56]);
            cpu.pc = i[56];
            cpu.npc = i[56].wrapping_add(2);
            cpu.set_sr(i[58]);
            (cpu.gbr, cpu.vbr, cpu.macl, cpu.mach, cpu.pr) = (i[57], i[61], i[64], i[65], i[66]);
            cpu.mask = 15;
            let mut b = Script { pc: i[56], ops: &ops, reads, writes, read: 0, write: 0, bad: vec![], fetching: true };
            for _ in 0..4 {
                b.fetching = true;
                cpu.step(&mut b, u64::MAX);
            }
            // (Theirs never stops between a branch and its delay slot.)
            if cpu.in_slot() {
                b.fetching = true;
                cpu.step(&mut b, u64::MAX);
            }
            let got = [cpu.pc, cpu.gbr, cpu.sr() & 0x303, cpu.macl, cpu.mach, cpu.pr];
            let want = PLACE.map(|k| if k == 58 { f[k] & 0x303 } else { f[k] });
            let mut what = b.bad;
            (0..6).filter(|k| got[*k] != want[*k]).for_each(|k| what.push(format!("{} {:X} not {:X}", NAMES[k], got[k], want[k])));
            (0..16).filter(|k| cpu.r[*k] != f[*k]).for_each(|k| what.push(format!("r{k} {:X} not {:X}", cpu.r[k], f[k])));
            if b.read != b.reads.len() || b.write != b.writes.len() {
                what.push(format!("{} reads of {}, {} writes of {}", b.read, b.reads.len(), b.write, b.writes.len()));
            }
            if !what.is_empty() {
                bad += 1;
                if example.is_empty() { example = format!("ops {ops:04X?}: {}", what.join(", ")) }
            }
        }
        cases += total;
        wrong += bad;
        if bad > 0 { println!("{}: {bad} of {total}: {example}", p.file_name().unwrap().to_string_lossy()) }
    }
    println!("{} of {all} files, {cases} cases, {wrong} wrong", files.len());
    assert!(cases > 0, "There were no tests in SST_SH4.");
    assert_eq!(wrong, 0);
}
