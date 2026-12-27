//! ELF files, as compilers for the console make: what's to be loaded, the
//! names in it, and which source lines came out where (DWARF's line tables).

use std::collections::HashMap;

pub struct Elf {
    pub entry: u32,
    /// Where each part goes in memory, and what's in it.
    pub parts: Vec<(u32, Vec<u8>)>,
    pub names: Vec<Name>,
    pub files: Vec<String>,
    /// Address, file and line; line 0 is where some code ends.
    pub lines: Vec<(u32, u32, u32)>,
}
pub struct Name {
    pub name: String,
    pub address: u32,
    pub size: u32,
    /// A function or a variable, or a label among them: not a file or a section.
    pub place: bool,
}

struct Bytes<'a> {
    b: &'a [u8],
    at: usize,
}
impl<'a> Bytes<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let s = self.b.get(self.at..self.at.checked_add(n)?)?;
        self.at += n;
        Some(s)
    }
    fn n(&mut self, n: usize) -> Option<u64> {
        Some(self.take(n)?.iter().fold(0, |v, b| v << 8 | *b as u64))
    }
    fn u8(&mut self) -> Option<u8> {
        self.n(1).map(|v| v as u8)
    }
    fn leb(&mut self) -> Option<u64> {
        let (mut v, mut shift) = (0u64, 0);
        loop {
            let b = self.u8()?;
            v |= ((b & 127) as u64).checked_shl(shift).unwrap_or(0);
            shift += 7;
            if b & 128 == 0 {
                return Some(v);
            }
        }
    }
    fn signed(&mut self) -> Option<i64> {
        let (mut v, mut shift) = (0i64, 0);
        loop {
            let b = self.u8()?;
            v |= ((b & 127) as i64).checked_shl(shift).unwrap_or(0);
            shift += 7;
            if b & 128 == 0 {
                return Some(if b & 64 != 0 && shift < 64 { v | -1i64 << shift } else { v });
            }
        }
    }
    fn text(&mut self) -> Option<String> {
        let rest = self.b.get(self.at..)?;
        let n = rest.iter().position(|c| *c == 0)?;
        self.at += n + 1;
        Some(String::from_utf8_lossy(&rest[..n]).into_owned())
    }
}
fn at(b: &[u8], at: usize) -> Bytes<'_> {
    Bytes { b, at }
}

pub fn parse(b: &[u8]) -> Result<Elf, String> {
    let bad = || "The ELF file’s damaged.".to_string();
    let w = |o: usize| at(b, o).n(4).map(|v| v as usize).ok_or_else(bad);
    let h = |o: usize| at(b, o).n(2).map(|v| v as usize).ok_or_else(bad);
    if b.get(4..6) != Some(&[1, 2]) || h(18)? != 42 {
        return Err("The ELF file isn’t for an SH-2 processor.".into());
    }
    let mut e = Elf { entry: w(24)? as u32, parts: vec![], names: vec![], files: vec![], lines: vec![] };
    let (programs, sections) = (w(28)?, w(32)?);
    for i in 0..h(44)? {
        let p = programs + i * h(42)?;
        let (kind, from, to, size, memory) = (w(p)?, w(p + 4)?, w(p + 12)?, w(p + 16)?, w(p + 20)?);
        if kind != 1 || size == 0 {
            continue;
        }
        let mut d = b.get(from..from.checked_add(size).ok_or_else(bad)?).ok_or_else(bad)?.to_vec();
        d.resize(memory.clamp(size, 4 << 20), 0);
        e.parts.push((to as u32, d));
    }
    let count = h(48)?;
    let section = |i: usize| -> Result<(usize, usize, &[u8], usize), String> {
        let s = sections + i * h(46)?;
        let (from, size) = (w(s + 16)?, w(s + 20)?);
        // (One that's all zeros isn't in the file.)
        Ok((w(s)?, w(s + 4)?, if w(s + 4)? == 8 { &[] } else { b.get(from..from.checked_add(size).ok_or_else(bad)?).ok_or_else(bad)? }, w(s + 24)?))
    };
    let mut named: HashMap<String, &[u8]> = HashMap::new();
    if count > 0 {
        let names = section(h(50)?)?.2;
        for i in 0..count {
            let s = section(i)?;
            named.insert(at(names, s.0).text().unwrap_or_default(), s.2);
            if s.1 == 2 {
                let text = section(s.3)?.2;
                for c in s.2.chunks_exact(16) {
                    let mut r = at(c, 0);
                    let mut n = |k| r.n(k).unwrap_or(0) as u32;
                    let (name, address, size, info, _, place) = (n(4), n(4), n(4), n(1), n(1), n(2));
                    let name = at(text, name as usize).text().unwrap_or_default();
                    // (Things that aren't anywhere, and names for whole files and sections, aren't wanted.)
                    if name.is_empty() || place == 0 || info & 15 > 2 {
                        continue;
                    }
                    e.names.push(Name { name, address, size, place: place < 0xFF00 });
                }
            }
        }
    }
    // (Without lines it still runs, and still has its names.)
    let empty: &[u8] = &[];
    let get = |n: &str| named.get(n).copied().unwrap_or(empty);
    let mut unit = at(get(".debug_line"), 0);
    let mut known = HashMap::new();
    while unit.at < unit.b.len() {
        let Some(n) = unit.n(4).filter(|n| *n < 0xFFFF_FFF0) else { break };
        let Some(d) = unit.take(n as usize) else { break };
        lines(d, get(".debug_line_str"), get(".debug_str"), &mut e, &mut known);
    }
    e.lines.sort_by_key(|l| (l.0, l.2 != 0));
    Ok(e)
}

/// One of DWARF's line programs: a small machine that writes the table out.
fn lines(d: &[u8], line_text: &[u8], text: &[u8], e: &mut Elf, known: &mut HashMap<String, u32>) -> Option<()> {
    let mut r = at(d, 0);
    let version = r.n(2)?;
    if !(2..=5).contains(&version) {
        return None;
    }
    if version >= 5 {
        r.n(2)?;
    }
    let length = r.n(4)? as usize;
    let start = r.at + length;
    let least = r.u8()? as u32;
    if version >= 4 {
        r.u8()?;
    }
    let is = r.u8()? != 0;
    let (base, range, first) = (r.u8()? as i8, r.u8()?.max(1), r.u8()?);
    let sizes = r.take(first.max(1) as usize - 1)?;
    let mut folders: Vec<String> = vec![];
    let mut files: Vec<String> = vec![];
    let join = |folder: &str, name: &str| if name.starts_with('/') || folder.is_empty() { name.to_string() } else { format!("{folder}/{name}") };
    if version >= 5 {
        for list in 0..2 {
            let n = r.u8()?;
            let shape: Vec<(u64, u64)> = (0..n).map(|_| Some((r.leb()?, r.leb()?))).collect::<Option<_>>()?;
            for _ in 0..r.leb()? {
                let (mut name, mut folder) = (String::new(), 0);
                for (what, form) in &shape {
                    let (mut s, mut v) = (String::new(), 0);
                    match form {
                        0x08 => s = r.text()?,
                        0x1F => s = at(line_text, r.n(4)? as usize).text()?,
                        0x0E => s = at(text, r.n(4)? as usize).text()?,
                        0x0B => v = r.n(1)?,
                        0x05 => v = r.n(2)?,
                        0x06 => v = r.n(4)?,
                        0x07 => v = r.n(8)?,
                        0x0F => v = r.leb()?,
                        0x1E => { r.take(16)?; }
                        0x09 => { let n = r.leb()? as usize; r.take(n)?; }
                        _ => return None,
                    }
                    match what { 1 => name = s, 2 => folder = v as usize, _ => {} }
                }
                if list == 0 {
                    let whole = folders.first().map_or(name.clone(), |f| join(f, &name));
                    folders.push(whole);
                } else {
                    files.push(join(folders.get(folder).map_or("", |f| f), &name));
                }
            }
        }
    } else {
        // (These count from 1.)
        folders.push(String::new());
        files.push(String::new());
        loop {
            let s = r.text()?;
            if s.is_empty() { break }
            folders.push(s);
        }
        loop {
            let s = r.text()?;
            if s.is_empty() { break }
            let folder = r.leb()? as usize;
            (r.leb()?, r.leb()?);
            files.push(join(folders.get(folder).map_or("", |f| f), &s));
        }
    }
    r.at = start;
    let ids: Vec<u32> = files.iter().map(|f| {
        *known.entry(tidy(f)).or_insert_with_key(|f| {
            e.files.push(f.clone());
            e.files.len() as u32 - 1
        })
    }).collect();
    let (mut address, mut file, mut line, mut statement) = (0u32, 1usize, 1u32, is);
    let mut rows: Vec<(u32, u32, u32)> = vec![];
    let row = |rows: &mut Vec<_>, address, file: usize, line, statement| if statement { if let Some(f) = ids.get(file) { rows.push((address, *f, line)) } };
    while r.at < d.len() {
        let op = r.u8()?;
        if op >= first {
            let n = op - first;
            address = address.wrapping_add((n / range) as u32 * least);
            line = line.wrapping_add_signed(base as i32 + (n % range) as i32);
            row(&mut rows, address, file, line, statement);
            continue;
        }
        match op {
            0 => {
                let n = r.leb()? as usize;
                let mut x = at(r.take(n)?, 0);
                match x.u8()? {
                    1 => {
                        rows.push((address, 0, 0));
                        // (What the linker threw away is left at 0.)
                        if rows[0].0 >= 0x20_0000 { e.lines.append(&mut rows) } else { rows.clear() }
                        (address, file, line, statement) = (0, 1, 1, is);
                    }
                    2 => address = x.n(4)? as u32,
                    _ => {}
                }
            }
            1 => row(&mut rows, address, file, line, statement),
            2 => address = address.wrapping_add(r.leb()? as u32 * least),
            3 => line = line.wrapping_add_signed(r.signed()? as i32),
            4 => file = r.leb()? as usize,
            5 => { r.leb()?; }
            6 => statement = !statement,
            8 => address = address.wrapping_add((255 - first) as u32 / range as u32 * least),
            9 => address = address.wrapping_add(r.n(2)? as u32),
            _ => for _ in 0..*sizes.get(op as usize - 1)? { r.leb()?; },
        }
    }
    Some(())
}

/// A path without its “..”s.
fn tidy(p: &str) -> String {
    let mut out: Vec<&str> = vec![];
    for c in p.split('/') {
        match c {
            "." => {}
            ".." if out.last().is_some_and(|o| !o.is_empty() && *o != "..") => { out.pop(); }
            c => out.push(c),
        }
    }
    out.join("/")
}
