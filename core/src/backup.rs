//! Backup memory, as the BIOS's library keeps it: blocks of 64 bytes (512 in
//! a cartridge), the first of which says it's been formatted. A save is a
//! block with its name and the numbers of the others it's in, and its data
//! follows on from those.

pub const FORMATTED: &[u8; 16] = b"BackUpRam Format";

// What the library answers.
pub const OK: u32 = 0;
pub const NOTHING: u32 = 1;
pub const UNFORMATTED: u32 = 2;
pub const FULL: u32 = 4;
pub const NOT_FOUND: u32 = 5;
pub const FOUND: u32 = 6;
pub const NO_MATCH: u32 = 7;

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Save {
    pub name: String,
    pub comment: String,
    pub language: u8,
    /// Minutes since the start of 1980.
    pub date: u32,
    pub size: u32,
    pub blocks: Vec<u16>,
}

pub fn block(m: &[u8]) -> usize {
    if m.len() <= 32 << 10 { 64 } else { 512 }
}
pub fn formatted(m: &[u8]) -> bool {
    m.len() >= 64 && m[..64].chunks(16).all(|c| c == FORMATTED)
}
pub fn format(m: &mut [u8]) {
    m.fill(0);
    let n = block(m);
    m[..n].chunks_mut(16).for_each(|c| c.copy_from_slice(FORMATTED));
}

/// The bytes of a save after its first block's marker, one after another.
struct Reader<'a> {
    m: &'a [u8],
    at: usize,
    /// Which of its blocks this is.
    n: usize,
    blocks: Vec<u16>,
}
impl Reader<'_> {
    fn next(&mut self) -> Option<u8> {
        let size = block(self.m);
        if self.at == size {
            self.n += 1;
            self.at = 4;
        }
        let v = self.m.get(*self.blocks.get(self.n)? as usize * size + self.at).copied();
        self.at += 1;
        v
    }
}

fn text(b: &[u8]) -> String {
    // (In Japanese it's Shift-JIS, of which only the plain letters are shown.)
    b.iter().take_while(|c| **c != 0).map(|c| if (32..127).contains(c) { *c as char } else { '?' }).collect::<String>().trim_end().to_string()
}

fn open(m: &[u8], first: u16) -> Option<(Save, Reader<'_>)> {
    let mut r = Reader { m, at: 4, n: 0, blocks: vec![first] };
    let head: Vec<u8> = (0..0x1E).map(|_| r.next()).collect::<Option<_>>()?;
    loop {
        let b = (r.next()? as u16) << 8 | r.next()? as u16;
        if b == 0 {
            break;
        }
        if r.blocks.len() > m.len() / block(m) {
            return None;
        }
        r.blocks.push(b);
    }
    let long = |a: usize| u32::from_be_bytes(head[a..a + 4].try_into().unwrap());
    Some((Save { name: text(&head[..11]), language: head[11], comment: text(&head[12..22]), date: long(22), size: long(26), blocks: r.blocks.clone() }, r))
}

pub fn list(m: &[u8]) -> Vec<Save> {
    if !formatted(m) {
        return vec![];
    }
    let n = block(m);
    (2..m.len() / n).filter(|b| m[b * n] == 0x80).filter_map(|b| open(m, b as u16).map(|s| s.0)).collect()
}
pub fn free(m: &[u8]) -> usize {
    let n = block(m);
    let used: usize = list(m).iter().map(|s| s.blocks.len()).sum();
    (m.len() / n).saturating_sub(2 + used)
}
pub fn read(m: &[u8], name: &str) -> Option<Vec<u8>> {
    let s = list(m).into_iter().find(|s| s.name == name)?;
    let (s, mut r) = open(m, s.blocks[0])?;
    (0..s.size.min(m.len() as u32)).map(|_| r.next()).collect()
}
pub fn delete(m: &mut [u8], name: &str) -> bool {
    let Some(s) = list(m).into_iter().find(|s| s.name == name) else { return false };
    let n = block(m);
    m[s.blocks[0] as usize * n..][..4].fill(0);
    true
}

/// How many blocks something of a size takes: its data, its name, and the list of the blocks itself.
pub fn needed(m: &[u8], size: usize) -> usize {
    let room = block(m) - 4;
    let mut n = 1;
    while n * room < 0x1E + size + n * 2 {
        n += 1;
    }
    n
}
/// Puts a save there, in place of any with its name. `raw` is its 11 letters, language and comment as they came.
pub fn write(m: &mut [u8], raw: &[u8; 22], date: u32, data: &[u8]) -> bool {
    let name = text(&raw[..11]);
    let size = block(m);
    let need = needed(m, data.len());
    let old = list(m).iter().find(|s| s.name == name).map_or(0, |s| s.blocks.len());
    if free(m) + old < need {
        return false;
    }
    delete(m, &name);
    let mut used = vec![false; m.len() / size];
    list(m).iter().flat_map(|s| s.blocks.clone()).for_each(|b| if let Some(u) = used.get_mut(b as usize) { *u = true });
    let blocks: Vec<usize> = (2..used.len()).filter(|b| !used[*b]).take(need).collect();
    let mut all = raw.to_vec();
    all.extend(date.to_be_bytes());
    all.extend((data.len() as u32).to_be_bytes());
    blocks[1..].iter().for_each(|b| all.extend((*b as u16).to_be_bytes()));
    all.extend([0, 0]);
    all.extend(data);
    let mut from = all.chunks(size - 4);
    for (i, b) in blocks.iter().enumerate() {
        let to = &mut m[b * size..(b + 1) * size];
        to.fill(0);
        if i == 0 {
            to[0] = 0x80;
        }
        if let Some(c) = from.next() {
            to[4..4 + c.len()].copy_from_slice(c);
        }
    }
    true
}

/// A save as a file on its own, in the form Saturn homebrew passes them round in: 64 bytes that say what it is, then its data.
pub fn export(m: &[u8], name: &str) -> Option<Vec<u8>> {
    let s = list(m).into_iter().find(|s| s.name == name)?;
    let data = read(m, name)?;
    let raw = &m[s.blocks[0] as usize * block(m) + 4..];
    let mut out = vec![0u8; 64];
    out[..4].copy_from_slice(b"Vmem");
    out[16..27].copy_from_slice(&raw[..11]);
    out[28..38].copy_from_slice(&raw[12..22]);
    out[39] = raw[11];
    out[40..44].copy_from_slice(&s.date.to_be_bytes());
    out[44..48].copy_from_slice(&s.size.to_be_bytes());
    out[48..50].copy_from_slice(&(s.blocks.len() as u16).to_be_bytes());
    out.extend(data);
    Some(out)
}
pub fn import(m: &mut [u8], file: &[u8]) -> Result<String, String> {
    if file.len() < 65 || !file.starts_with(b"Vmem") {
        return Err("That isn’t a Saturn save (a .bup file).".into());
    }
    if !formatted(m) {
        format(m);
    }
    let mut raw = [0; 22];
    raw[..11].copy_from_slice(&file[16..27]);
    raw[11] = file[39];
    raw[12..].copy_from_slice(&file[28..38]);
    let date = u32::from_be_bytes(file[40..44].try_into().unwrap());
    let size = u32::from_be_bytes(file[44..48].try_into().unwrap()) as usize;
    let data = &file[64..];
    if write(m, &raw, date, &data[..size.min(data.len())]) { Ok(text(&raw[..11])) } else { Err("There isn’t room for it.".into()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn raw(n: &str) -> [u8; 22] {
        let mut r = [0; 22];
        r[..n.len()].copy_from_slice(n.as_bytes());
        r[12..16].copy_from_slice(b"Test");
        r
    }

    #[test]
    fn saves() {
        for size in [32 << 10, 512 << 10] {
            let mut m = vec![0xAA; size];
            assert!(!formatted(&m) && list(&m).is_empty());
            format(&mut m);
            let all = free(&m);
            assert_eq!(all, size / block(&m) - 2);
            let big: Vec<u8> = (0..9000u32).map(|i| (i ^ i >> 8) as u8).collect();
            assert!(write(&mut m, &raw("GAME_ONE"), 123, b"hello") && write(&mut m, &raw("GAME_TWO"), 456, &big));
            let l = list(&m);
            assert_eq!((l.len(), l[1].name.as_str(), l[1].comment.as_str(), l[1].date, l[1].size), (2, "GAME_TWO", "Test", 456, 9000));
            assert_eq!(free(&m), all - 1 - needed(&m, 9000));
            assert_eq!((read(&m, "GAME_ONE").as_deref(), read(&m, "GAME_TWO")), (Some(&b"hello"[..]), Some(big.clone())));
            // Out as a file, in again somewhere else, and over the top of itself.
            let f = export(&m, "GAME_TWO").unwrap();
            assert!(delete(&mut m, "GAME_TWO") && !delete(&mut m, "GAME_TWO"));
            assert_eq!(free(&m), all - 1);
            assert_eq!(import(&mut m, &f).as_deref(), Ok("GAME_TWO"));
            assert_eq!(import(&mut m, &f).as_deref(), Ok("GAME_TWO"));
            assert_eq!((read(&m, "GAME_TWO"), list(&m).len()), (Some(big), 2));
            assert!(!write(&mut m, &raw("TOO_BIG"), 0, &vec![0; size]));
        }
    }
}
