//! Names for addresses: programs' own, symbol files', the hardware's, and where source lines are.

use crate::asm::Sort;
use crate::names::{self, fold};
use std::collections::{BTreeMap, HashMap};
use std::path::Path;

#[derive(Default)]
pub struct Symbols {
    /// By where they really are: see `fold`. The last named wins.
    by_address: BTreeMap<u32, (String, u32)>,
    by_name: HashMap<String, u32>,
    pub files: Vec<String>,
    /// Address, file, line; in order. Line 0 ends some code.
    lines: Vec<(u32, u32, u32)>,
    /// Where it changes between code and things that aren't.
    sorts: BTreeMap<u32, Sort>,
    /// Our own BIOS's, if that's what it's using.
    bios: BTreeMap<u32, &'static str>,
}

impl Symbols {
    pub fn new(ours: bool) -> Symbols {
        let mut s = Symbols::default();
        s.with_bios(ours);
        s
    }
    /// Whether there are names for the BIOS: there are for ours.
    pub fn with_bios(&mut self, ours: bool) {
        self.bios = if ours { crate::bios::names().iter().map(|(n, a)| (*a, n.as_str())).collect() } else { BTreeMap::new() };
    }

    pub fn len(&self) -> usize {
        self.by_name.len()
    }
    pub fn is_empty(&self) -> bool {
        self.by_name.is_empty()
    }
    pub fn clear(&mut self) {
        *self = Symbols { bios: std::mem::take(&mut self.bios), ..Symbols::default() };
    }
    pub fn add(&mut self, name: &str, address: u32) {
        self.by_name.insert(name.to_lowercase(), address);
        self.by_address.insert(fold(address), (name.into(), address));
    }
    pub fn address(&self, name: &str) -> Option<u32> {
        self.by_name.get(&name.to_lowercase()).copied().or_else(|| names::address(name)).or_else(|| self.bios.iter().find(|b| b.1.eq_ignore_ascii_case(name)).map(|b| *b.0))
    }
    pub fn exact(&self, a: u32) -> Option<&str> {
        self.by_address.get(&fold(a)).map(|s| s.0.as_str()).or_else(|| self.bios.get(&a).copied())
    }
    /// A name of its own, or the hardware's.
    pub fn label(&self, a: u32) -> Option<String> {
        self.exact(a).map(String::from).or_else(|| names::hardware(a))
    }
    /// The symbol an address is in, where that is, and how far in.
    pub fn at(&self, a: u32) -> Option<(&str, u32, u32)> {
        let a = fold(a);
        if a < 0x8_0000 {
            let (from, n) = self.bios.range(..=a).next_back()?;
            return Some((n, *from, a - from));
        }
        let (from, n) = self.by_address.range(a & 0xFFF0_0000..=a).next_back()?;
        (a - from < 0x1_0000).then_some((n.0.as_str(), n.1, a - from))
    }
    /// Whether an address has code or something else at it, if that's known.
    pub fn sort(&self, a: u32) -> Option<Sort> {
        let a = fold(a);
        if a < 0x8_0000 {
            return (!self.bios.is_empty()).then_some(Sort::Code);
        }
        self.sorts.range(a & 0xFFF0_0000..=a).next_back().map(|s| *s.1)
    }
    /// "main", "main+0x14".
    pub fn describe(&self, a: u32) -> Option<String> {
        names::hardware(a).or_else(|| self.at(a).map(|(s, _, off)| if off == 0 { s.into() } else { format!("{s}+0x{off:X}") }))
    }
    pub fn name(&self, a: u32) -> String {
        self.describe(a).unwrap_or(format!("0x{a:08X}"))
    }

    pub fn search(&self, text: &str, max: usize) -> Vec<(String, u32)> {
        let t = text.to_lowercase();
        let mut v: Vec<(String, u32)> = self.by_address.values().cloned().chain(names::all()).filter(|s| s.0.to_lowercase().contains(&t)).collect();
        v.sort_by_key(|s| (s.0.to_lowercase() != t, !s.0.to_lowercase().starts_with(&t), s.1));
        v.truncate(max);
        v
    }

    pub fn line(&self, a: u32) -> Option<(&str, u32)> {
        let a = fold(a);
        let i = self.lines.partition_point(|l| l.0 <= a);
        let l = self.lines[..i].last()?;
        (l.2 != 0).then(|| (self.files[l.1 as usize].as_str(), l.2))
    }
    /// The first address of a line, or the next with any code.
    pub fn line_address(&self, file: &str, line: u32) -> Option<(u32, u32)> {
        let tail = |p: &str| p.rsplit(['/', '\\']).next().unwrap_or(p).to_lowercase();
        let exact: Vec<u32> = (0..self.files.len() as u32).filter(|&i| self.files[i as usize] == file).collect();
        let files = if exact.is_empty() { (0..self.files.len() as u32).filter(|&i| tail(&self.files[i as usize]) == tail(file)).collect() } else { exact };
        self.lines.iter().filter(|l| files.contains(&l.1) && l.2 >= line && l.2 < line + 20).min_by_key(|l| (l.2, l.0)).map(|l| (l.0, l.2))
    }

    /// Lines of source: where each is, how long, its file, and its number.
    fn take_lines(&mut self, mut v: Vec<(u32, u32, u32, u32)>) {
        for l in v.iter_mut() {
            l.0 = fold(l.0);
        }
        v.sort();
        let mut end = None;
        for (at, length, file, line) in v {
            if let Some(e) = end.filter(|e| *e < at) {
                self.lines.push((e, 0, 0));
            }
            self.lines.push((at, file, line));
            end = Some(at + length);
        }
        if let Some(e) = end {
            self.lines.push((e, 0, 0));
        }
        self.lines.sort_by_key(|l| (l.0, l.2 != 0));
    }

    /// Takes in what's known of a program that's been assembled here.
    pub fn take(&mut self, p: &crate::asm::Program) {
        for (n, a, place) in &p.labels {
            // (A constant has a value but isn't the name of a place.)
            if *place {
                self.add(n, *a);
            } else {
                self.by_name.insert(n.to_lowercase(), *a);
            }
        }
        for l in &p.lines {
            if !l.bytes.is_empty() && self.sort(l.address) != Some(l.sort) {
                self.sorts.insert(fold(l.address), l.sort);
            }
        }
        // (What's past the end of each part isn't any of it.)
        let starts: std::collections::HashSet<u32> = p.lines.iter().filter(|l| !l.bytes.is_empty()).map(|l| fold(l.address)).collect();
        for l in p.lines.iter().filter(|l| !l.bytes.is_empty()) {
            let end = fold(l.address) + l.bytes.len() as u32;
            if !starts.contains(&end) {
                self.sorts.insert(end, Sort::Code);
            }
        }
        let base = self.files.len() as u32;
        self.files.extend(p.files.iter().cloned());
        self.take_lines(p.lines.iter().filter(|l| l.line > 0).map(|l| (l.address, l.bytes.len() as u32, base + l.file as u32, l.line)).collect());
    }

    /// Takes what an ELF file knows: names and lines.
    pub fn take_elf(&mut self, b: &[u8]) -> Result<(), String> {
        let e = crate::elf::parse(b)?;
        for n in &e.names {
            // (C's names have a _ in front, from this compiler.)
            let name = n.name.strip_prefix('_').filter(|x| !x.is_empty()).unwrap_or(&n.name);
            if n.place && n.address != 0 { self.add(name, n.address) } else { self.by_name.insert(name.to_lowercase(), n.address); }
        }
        let base = self.files.len() as u32;
        self.files.extend(e.files);
        self.lines.extend(e.lines.iter().map(|l| (fold(l.0), if l.2 == 0 { 0 } else { base + l.1 }, l.2)));
        self.lines.sort_by_key(|l| (l.0, l.2 != 0));
        Ok(())
    }

    /// Reads a symbol file: an ELF, a linker's map, or a name and an address to a line however it's put.
    /// Says how many names and lines there were.
    pub fn load(&mut self, path: &Path) -> Result<(usize, usize), String> {
        let b = std::fs::read(path).map_err(|e| e.to_string())?;
        let before = (self.len(), self.lines.len());
        if b.starts_with(b"\x7FELF") { self.take_elf(&b)? } else { self.plain(&String::from_utf8_lossy(&b)) }
        if (self.len(), self.lines.len()) == before && before.0 == 0 {
            return Err("There are no symbols in it.".into());
        }
        Ok((self.len().saturating_sub(before.0), self.lines.len().saturating_sub(before.1)))
    }

    fn plain(&mut self, t: &str) {
        let map = t.contains("Memory Configuration");
        for l in t.lines() {
            let l = l.split(';').next().unwrap().trim();
            let w = l.split_whitespace();
            if map && w.count() != 2 {
                // (The rest of it's sections and the files they came from.)
                continue;
            }
            if let Some((n, a)) = parse(l) {
                self.add(&n, a);
            }
        }
    }
}

/// A line with a name and an address.
fn parse(l: &str) -> Option<(String, u32)> {
    let w: Vec<&str> = l.split([' ', '\t', '=', ',']).filter(|w| !w.is_empty()).collect();
    let hex = |h: &str| u32::from_str_radix(h, 16).ok();
    let marked = |w: &str| hex(w.strip_prefix('$').or(w.strip_prefix("0x"))?.trim_end_matches(':'));
    let bare = |w: &str| if (4..=8).contains(&w.len()) { hex(w) } else { None };
    let named = |w: &str| {
        let n = w.trim_end_matches(':');
        (n.starts_with(|c: char| c.is_ascii_alphabetic() || "_@.:".contains(c)) && n.len() > 1 && !matches!(n.to_lowercase().as_str(), "equ" | "abs")).then(|| n.to_string())
    };
    let i = w.iter().position(|w| marked(w).is_some()).or_else(|| w.iter().position(|w| bare(w).is_some() && w.starts_with(|c: char| c.is_ascii_digit()))).or_else(|| w.iter().rposition(|w| bare(w).is_some()))?;
    let a = marked(w[i]).or_else(|| bare(w[i]))?;
    let n = w.iter().enumerate().filter(|(k, _)| *k != i).find_map(|(_, w)| named(w))?;
    Some((n, a))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_of_symbols() {
        for (l, n, a) in [("06004100 T main", "main", 0x0600_4100), ("0x06010010 player_x", "player_x", 0x0601_0010), ("main = $06004200", "main", 0x0600_4200), ("06004010 00000020 t loop", "loop", 0x0600_4010), ("Reset 060040C0", "Reset", 0x0600_40C0)] {
            assert_eq!(parse(l), Some((n.into(), a)), "{l}");
        }
        assert_eq!(parse("nothing here"), None);
    }

    #[test]
    fn files_of_symbols() {
        let d = std::env::temp_dir().join(format!("macsaturn-symbols-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let mut s = Symbols::default();
        let p = d.join("a.map");
        std::fs::write(&p, "Archive member included\nMemory Configuration\n .text.main     0x06004400       0x20 main.o\n                0x06004400                main\n").unwrap();
        s.load(&p).unwrap();
        assert_eq!((s.len(), s.address("MAIN")), (1, Some(0x0600_4400)));
        assert_eq!(s.describe(0x2600_4412).as_deref(), Some("main+0x12"));
        std::fs::remove_dir_all(&d).unwrap();
    }
}
