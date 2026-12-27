//! Disc images: CUE sheets with their BINs, bare BIN, ISO and IMG files, CloneCD's and Alcohol's, and CHD.

use std::fs::File;
use crate::zip;
use std::io::{BufReader, Read, Seek};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub const SECTOR: usize = 2352;
pub type Sector = [u8; SECTOR];
const SYNC: [u8; 12] = [0, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 0];

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Audio,
    Data,
}

#[derive(Clone, Debug)]
pub struct Track {
    pub number: u8,
    pub kind: Kind,
    /// Where its gap (index 0) and the track proper (index 1) begin, and where it ends, in sectors from 00:02:00.
    pub gap: i32,
    pub start: i32,
    pub end: i32,
    source: usize,
    /// Where in the source the sector at `gap_in_file` is.
    offset: u64,
    /// The first sector that's in the file: a PREGAP isn't.
    first: i32,
    stride: usize,
    form: Form,
}

/// What each of the file's sectors has.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Form {
    Raw,
    /// Audio with its bytes the other way round, as CHD has it.
    Swapped,
    /// 2048 bytes of data.
    Cooked,
    /// Without sync and header.
    Headless,
}

enum Source {
    File(File),
    Memory(Vec<u8>),
    Chd(Box<Mutex<ChdFile>>),
}

/// Somewhere to read from, whether that's a file or memory.
trait Bytes: Read + Seek + Send {}
impl<T: Read + Seek + Send> Bytes for T {}

struct ChdFile {
    chd: chd::Chd<Box<dyn Bytes>>,
    hunk: Vec<u8>,
    compressed: Vec<u8>,
    loaded: Option<u32>,
}

impl Source {
    fn read(&self, at: u64, out: &mut [u8]) -> bool {
        match self {
            Source::File(f) => {
                #[cfg(unix)]
                {
                    std::os::unix::fs::FileExt::read_exact_at(f, out, at).is_ok()
                }
                #[cfg(not(unix))]
                {
                    let mut f = f;
                    f.seek(std::io::SeekFrom::Start(at)).is_ok() && f.read_exact(out).is_ok()
                }
            }
            Source::Memory(m) => match m.get(at as usize..at as usize + out.len()) {
                Some(s) => {
                    out.copy_from_slice(s);
                    true
                }
                None => false,
            },
            Source::Chd(c) => {
                let mut c = c.lock().unwrap();
                let size = c.hunk.len() as u64;
                let hunk = (at / size) as u32;
                if c.loaded != Some(hunk) {
                    let ChdFile { chd, hunk: buffer, compressed, loaded } = &mut *c;
                    *loaded = None;
                    let ok = chd.hunk(hunk).and_then(|mut h| h.read_hunk_in(compressed, buffer)).is_ok();
                    if !ok {
                        return false;
                    }
                    *loaded = Some(hunk);
                }
                let o = (at % size) as usize;
                match c.hunk.get(o..o + out.len()) {
                    Some(s) => {
                        out.copy_from_slice(s);
                        true
                    }
                    None => false,
                }
            }
        }
    }
}

pub struct Disc {
    pub tracks: Vec<Track>,
    sources: Vec<Source>,
    pub path: Option<PathBuf>,
    /// What the disc says about itself, if it's a Saturn's.
    pub about: Option<About>,
    pub label: String,
}

/// From the first sector of a Saturn disc.
#[derive(Clone, Debug, Default)]
pub struct About {
    pub maker: String,
    pub serial: String,
    pub version: String,
    pub date: String,
    /// The letters of the areas it's for.
    pub areas: String,
    pub controls: String,
    pub title: String,
    /// The first file, and where it's to go.
    pub first: Option<String>,
    pub start: u32,
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Region {
    Japan,
    #[default]
    America,
    Europe,
}
impl Region {
    pub const ALL: [Region; 3] = [Region::Japan, Region::America, Region::Europe];
    pub fn name(self) -> &'static str {
        match self { Region::Japan => "Japan", Region::America => "America", Region::Europe => "Europe" }
    }
    /// The number the SMPC has for it.
    pub fn code(self) -> u8 {
        match self { Region::Japan => 1, Region::America => 4, Region::Europe => 12 }
    }
    pub fn pal(self) -> bool {
        self == Region::Europe
    }
    pub fn named(n: &str) -> Option<Region> {
        Region::ALL.into_iter().find(|r| r.name().eq_ignore_ascii_case(n))
    }
}
impl About {
    /// The region a disc's best played in, going by a preference if it's for that.
    pub fn region(&self, preferred: Region) -> Region {
        let has = |r: Region| self.areas.contains(match r { Region::Japan => 'J', Region::America => 'U', Region::Europe => 'E' });
        [preferred, Region::America, Region::Europe, Region::Japan].into_iter().find(|r| has(*r)).unwrap_or(preferred)
    }
}

pub fn bcd(v: u8) -> u8 {
    v / 10 << 4 | v % 10
}
pub fn unbcd(v: u8) -> u8 {
    (v >> 4) * 10 + (v & 15)
}
/// Minutes, seconds and frames of an absolute time.
pub fn msf(lba: i32) -> [u8; 3] {
    let f = (lba + 150).max(0);
    [(f / 4500).min(99) as u8, (f / 75 % 60) as u8, (f % 75) as u8]
}

#[derive(Clone, Debug)]
pub struct Entry {
    pub name: String,
    pub lba: i32,
    pub size: u32,
    pub directory: bool,
}

/// Where a disc's files are: a folder, or a ZIP that's been unpacked.
enum Place {
    Folder(PathBuf),
    Zip(Vec<(String, Vec<u8>)>),
}
impl Place {
    /// A file a sheet names, whatever case it's in, and wherever the sheet thinks it is.
    fn find(&self, file: &str) -> Option<String> {
        let last = file.rsplit(['/', '\\']).next()?;
        match self {
            Place::Folder(d) if d.join(last).exists() => Some(last.into()),
            Place::Folder(d) => std::fs::read_dir(d).ok()?.flatten().map(|e| name(&e.path())).find(|n| n.eq_ignore_ascii_case(last)),
            Place::Zip(l) => l.iter().map(|f| &f.0).find(|n| n.eq_ignore_ascii_case(last)).cloned(),
        }
    }
    fn with(&self, file: &str, extension: &str) -> Option<String> {
        self.find(&name(&Path::new(file).with_extension(extension)))
    }
    fn read(&self, file: &str) -> Result<Vec<u8>, String> {
        match self {
            Place::Folder(d) => std::fs::read(d.join(file)).map_err(|e| format!("Can’t read {file}: {e}")),
            Place::Zip(l) => l.iter().find(|f| f.0 == file).map(|f| f.1.clone()).ok_or(format!("{file} isn’t in the ZIP.")),
        }
    }
    /// A file, and how long it is. (One from a ZIP is taken out of it: there's only one use for each.)
    fn open(&mut self, file: &str) -> Result<(Source, u64), String> {
        match self {
            Place::Folder(d) => {
                let f = File::open(d.join(file)).map_err(|e| format!("Can’t open {file}: {e}"))?;
                let n = f.metadata().map_err(|e| e.to_string())?.len();
                Ok((Source::File(f), n))
            }
            Place::Zip(l) => {
                let b = l.iter_mut().find(|f| f.0 == file).map(|f| std::mem::take(&mut f.1)).ok_or(format!("{file} isn’t in the ZIP."))?;
                let n = b.len() as u64;
                Ok((Source::Memory(b), n))
            }
        }
    }
}

impl Disc {
    pub fn open(path: &Path) -> Result<Disc, String> {
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
        let mut disc = if ext == "zip" {
            let l = zip::files(&std::fs::read(path).map_err(|e| format!("Can’t read {}: {e}", name(path)))?)?;
            let l: Vec<_> = l.into_iter().map(|(n, b)| (name(Path::new(&n)), b)).collect();
            // (The sheet, if there is one, says what the rest are.)
            let kind = |x: &str| l.iter().map(|f| f.0.clone()).find(|n| n.to_lowercase().ends_with(x));
            let first = [".cue", ".ccd", ".mds", ".chd", ".iso", ".img", ".bin"].iter().find_map(|x| kind(x)).ok_or(format!("There’s no disc in {}.", name(path)))?;
            Self::from_place(&mut Place::Zip(l), &first)?
        } else {
            Self::from_place(&mut Place::Folder(path.parent().map_or(PathBuf::from("."), |p| p.to_path_buf())), &name(path))?
        };
        disc.path = Some(path.to_path_buf());
        disc.identify();
        Ok(disc)
    }

    fn from_place(at: &mut Place, file: &str) -> Result<Disc, String> {
        let ext = Path::new(file).extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
        match ext.as_str() {
            "cue" => Self::cue(at, file),
            "chd" => Self::chd(at, file),
            // A CloneCD sheet: its picture of the disc is beside it.
            "ccd" => Self::clone_cd(at, file),
            "img" if let Some(s) = at.with(file, "ccd") => Self::clone_cd(at, &s).or_else(|_| Self::flat(at, file)),
            // Alcohol's: a sheet, and a picture.
            "mds" => Self::alcohol(at, file),
            "mdf" if let Some(s) = at.with(file, "mds") => Self::alcohol(at, &s),
            "bin" if let Some(s) = at.with(file, "cue") => Self::cue(at, &s).or_else(|_| Self::flat(at, file)),
            _ => Self::flat(at, file),
        }
    }

    /// A disc of one data track, from memory (2048- or 2352-byte sectors).
    pub fn from_bytes(data: Vec<u8>) -> Result<Disc, String> {
        let (len, raw) = (data.len(), data.starts_with(&SYNC));
        let mut d = Self::single(Source::Memory(data), len as u64, raw)?;
        d.identify();
        Ok(d)
    }

    fn new(tracks: Vec<Track>, sources: Vec<Source>) -> Disc {
        Disc {
            tracks, sources, path: None, about: None, label: String::new(),
        }
    }

    fn single(source: Source, len: u64, raw: bool) -> Result<Disc, String> {
        let stride = if raw { SECTOR } else { 2048 };
        if len < stride as u64 * 16 {
            return Err("It’s too small to be a disc image.".into());
        }
        let t = Track {
            number: 1, kind: Kind::Data, gap: -150, start: 0, end: (len / stride as u64) as i32, source: 0, offset: 0,
            first: 0, stride, form: if raw { Form::Raw } else { Form::Cooked },
        };
        Ok(Self::new(vec![t], vec![source]))
    }

    fn flat(at: &mut Place, file: &str) -> Result<Disc, String> {
        let (f, len) = at.open(file)?;
        let mut head = [0u8; 12];
        f.read(0, &mut head);
        let raw = head == SYNC;
        if !raw && len % 2048 != 0 {
            return Err(format!("{} isn’t a disc image MacSaturn knows.", file));
        }
        Self::single(f, len, raw)
    }

    fn cue(at: &mut Place, sheet: &str) -> Result<Disc, String> {
        let bytes = at.read(sheet)?;
        let text = String::from_utf8_lossy(&bytes);
        let mut sources = Vec::new();
        let mut lens: Vec<u64> = Vec::new();
        let mut bases = Vec::new();
        struct Raw {
            number: u8,
            kind: Kind,
            stride: usize,
            form: Form,
            source: usize,
            pregap: i32,
            index: [Option<i32>; 2],
        }
        let mut raw: Vec<Raw> = Vec::new();
        let mut missing = false;
        for line in text.lines() {
            let line = line.trim().trim_start_matches('\u{feff}');
            let (word, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
            match word.to_uppercase().as_str() {
                "FILE" => {
                    let rest = rest.trim();
                    let file = if let Some(q) = rest.strip_prefix('"') {
                        q.split('"').next().unwrap_or("")
                    } else {
                        rest.rsplit_once(char::is_whitespace).map_or(rest, |p| p.0)
                    };
                    let Some(p) = at.find(file) else {
                        // (Without its music it'll still run.)
                        if !raw.is_empty() {
                            missing = true;
                            continue;
                        }
                        return Err(format!("{sheet} needs {file}, which isn’t beside it."));
                    };
                    missing = false;
                    let (f, len) = at.open(&p)?;
                    let base = if rest.to_uppercase().ends_with("WAVE") { wave_data(&f, len) } else { 0 };
                    sources.push(f);
                    lens.push(len - base);
                    bases.push(base);
                }
                "TRACK" | "INDEX" | "PREGAP" if missing => {}
                "TRACK" => {
                    let mut w = rest.split_whitespace();
                    let number = w.next().and_then(|n| n.parse().ok()).ok_or("The cue sheet has a track without a number.")?;
                    let mode = w.next().unwrap_or("").to_uppercase();
                    let (kind, stride, form) = match mode.as_str() {
                        "AUDIO" => (Kind::Audio, 2352, Form::Raw),
                        "MODE1/2048" | "MODE2/2048" => (Kind::Data, 2048, Form::Cooked),
                        "MODE1/2336" | "MODE2/2336" => (Kind::Data, 2336, Form::Headless),
                        "MODE1/2352" | "MODE2/2352" => (Kind::Data, 2352, Form::Raw),
                        m => return Err(format!("The cue sheet has a track of a kind MacSaturn doesn’t know ({m}).")),
                    };
                    let source = sources.len().checked_sub(1).ok_or("The cue sheet has a track before any file.")?;
                    raw.push(Raw { number, kind, stride, form, source, pregap: 0, index: [None; 2] });
                }
                "PREGAP" => {
                    if let (Some(t), Some(n)) = (raw.last_mut(), parse_msf(rest)) {
                        t.pregap = n;
                    }
                }
                "INDEX" => {
                    let mut w = rest.split_whitespace();
                    let n: usize = w.next().and_then(|n| n.parse().ok()).unwrap_or(99);
                    if let (Some(t), Some(at), 0..=1) = (raw.last_mut(), w.next().and_then(parse_msf), n) {
                        t.index[n] = Some(at);
                    }
                }
                _ => {}
            }
        }
        if raw.is_empty() {
            return Err(format!("{} has no tracks.", sheet));
        }
        // Lay them out, a file after another.
        let mut tracks: Vec<Track> = Vec::new();
        let mut at = 0;
        for i in 0..raw.len() {
            let r = &raw[i];
            let start = r.index[1].ok_or("The cue sheet has a track without an INDEX 01.")?;
            let from = r.index[0].unwrap_or(start);
            let begins_file = i == 0 || raw[i - 1].source != r.source;
            let to = match raw.get(i + 1) {
                Some(n) if n.source == r.source => n.index[0].or(n.index[1]).unwrap_or(start),
                _ => (lens[r.source] / r.stride as u64) as i32,
            };
            let from = if begins_file { 0.min(from) } else { from };
            if to < start {
                return Err(format!("{}’s tracks are out of order, or its files are too short.", sheet));
            }
            let gap = if i == 0 { -150 } else { at };
            let first = at + r.pregap;
            tracks.push(Track {
                number: r.number, kind: r.kind, gap, start: first + start - from, end: first + to - from, source: r.source,
                offset: bases[r.source] + from as u64 * r.stride as u64, first, stride: r.stride, form: r.form,
            });
            at = first + to - from;
        }
        Ok(Self::new(tracks, sources))
    }

    fn chd(at: &mut Place, file: &str) -> Result<Disc, String> {
        let bad = |e: chd::Error| format!("Can’t read {file}: {e}");
        let from: Box<dyn Bytes> = match at.open(file)?.0 {
            Source::File(f) => Box::new(BufReader::new(f)),
            Source::Memory(m) => Box::new(std::io::Cursor::new(m)),
            Source::Chd(_) => unreachable!(),
        };
        let mut chd = chd::Chd::open(from, None).map_err(bad)?;
        let hunk = chd.get_hunksized_buffer();
        let refs: Vec<_> = chd.metadata_refs().collect();
        let mut tracks = Vec::new();
        let (mut lba, mut frame) = (0i32, 0u64);
        for r in refs {
            let Ok(m) = r.read(chd.inner()) else { continue };
            let tag = m.metatag.to_be_bytes();
            if &tag != b"CHT2" && &tag != b"CHTR" {
                continue;
            }
            let text = String::from_utf8_lossy(&m.value).into_owned();
            let field = |k: &str| {
                text.split([' ', '\0']).find_map(|w| w.strip_prefix(k).and_then(|w| w.strip_prefix(':'))).unwrap_or("").to_string()
            };
            let number = |k: &str| field(k).parse::<i32>().unwrap_or(0);
            let (frames, pregap) = (number("FRAMES"), number("PREGAP"));
            let (kind, form) = match field("TYPE").as_str() {
                "AUDIO" => (Kind::Audio, Form::Swapped),
                "MODE1_RAW" | "MODE2_RAW" => (Kind::Data, Form::Raw),
                "MODE1" | "MODE2_FORM1" => (Kind::Data, Form::Cooked),
                "MODE2" | "MODE2_FORM_MIX" => (Kind::Data, Form::Headless),
                t => return Err(format!("{} has a track of a kind MacSaturn doesn’t know ({t}).", file)),
            };
            // (PGTYPE begins with V when the gap is in the file.)
            let held = field("PGTYPE").starts_with('V');
            let first_track = tracks.is_empty();
            let missing = if held || first_track { 0 } else { pregap };
            let first = lba + missing;
            tracks.push(Track {
                number: number("TRACK") as u8, kind, gap: if first_track { -150 } else { lba },
                start: first + if held { pregap } else { 0 }, end: first + frames, source: 0, offset: frame * 2448, first,
                stride: 2448, form,
            });
            lba = first + frames;
            frame += (frames as u64).div_ceil(4) * 4;
        }
        if tracks.is_empty() {
            return Err(format!("{file} isn’t of a CD."));
        }
        let c = ChdFile { chd, hunk, compressed: Vec::new(), loaded: None };
        Ok(Self::new(tracks, vec![Source::Chd(Box::new(Mutex::new(c)))]))
    }

    fn clone_cd(at: &mut Place, sheet: &str) -> Result<Disc, String> {
        let text = at.read(sheet)?;
        let text = String::from_utf8_lossy(&text).to_lowercase();
        let image = at.with(sheet, "img").ok_or(format!("{sheet} needs its .img, which isn’t beside it."))?;
        // Each [Entry] has a track, or the end of them all, and where it is.
        let (mut found, mut end): (Vec<(u8, bool, i32)>, i32) = (vec![], i32::MAX);
        for part in text.split("[entry").skip(1) {
            let get = |k: &str| part.lines().filter_map(|l| l.split_once('=')).find(|l| l.0.trim() == k).and_then(|l| { let v = l.1.trim(); v.strip_prefix("0x").map_or(v.parse().ok(), |h| i32::from_str_radix(h, 16).ok()) });
            let (Some(point), Some(at)) = (get("point"), get("plba")) else { continue };
            match point {
                1..=99 => found.push((point as u8, get("control").unwrap_or(0) & 4 != 0, at)),
                0xA2 => end = end.min(at),
                _ => {}
            }
        }
        if found.is_empty() {
            return Self::flat(at, &image);
        }
        found.sort();
        let (f, len) = at.open(&image)?;
        end = end.min((len / SECTOR as u64) as i32);
        Ok(Self::new(whole(&found, end, SECTOR, 0), vec![f]))
    }

    fn alcohol(at: &mut Place, sheet: &str) -> Result<Disc, String> {
        let b = at.read(sheet)?;
        let bad = || format!("{sheet} isn’t a disc image MacSaturn knows.");
        if !b.starts_with(b"MEDIA DESCRIPTOR") {
            return Err(bad());
        }
        let n = |at: usize, k: usize| b.get(at..at + k).map(|b| b.iter().rev().fold(0u64, |v, b| v << 8 | *b as u64)).ok_or_else(bad);
        let session = n(0x50, 4)? as usize;
        let (count, blocks) = (n(session + 10, 1)? as usize, n(session + 0x14, 4)? as usize);
        let mut tracks: Vec<Track> = vec![];
        for i in 0..count {
            let t = blocks + i * 0x50;
            let (mode, point) = (n(t, 1)?, n(t + 4, 1)?);
            if !(1..=99).contains(&point) {
                continue;
            }
            let stride = n(t + 0x10, 2)? as usize;
            let (extra, start) = (n(t + 12, 4)? as usize, n(t + 0x24, 4)? as i32);
            let (gap, length) = (n(extra, 4)? as i32, n(extra + 4, 4)? as i32);
            let form = match stride { 2048 => Form::Cooked, 2336 => Form::Headless, 2352 | 2448 => Form::Raw, _ => return Err(bad()) };
            let kind = if mode & 7 == 1 { Kind::Audio } else { Kind::Data };
            tracks.push(Track { number: point as u8, kind, gap: if tracks.is_empty() { -150 } else { start - gap }, start, end: start + length, source: 0, offset: n(t + 0x28, 8)?, first: start, stride, form });
        }
        if tracks.is_empty() {
            return Err(bad());
        }
        let image = at.with(sheet, "mdf").ok_or(format!("{sheet} needs its .mdf, which isn’t beside it."))?;
        Ok(Self::new(tracks, vec![at.open(&image)?.0]))
    }

    // MARK: Reading

    /// Where the lead-out begins.
    pub fn end(&self) -> i32 {
        self.tracks.last().unwrap().end
    }

    /// The track (its index in `tracks`) at a sector.
    pub fn track_at(&self, lba: i32) -> usize {
        self.tracks.iter().rposition(|t| lba >= t.gap).unwrap_or(0)
    }

    /// A whole raw sector. Gaps that aren't in the image are silence.
    pub fn read(&self, lba: i32, out: &mut Sector) -> bool {
        out.fill(0);
        if lba >= self.end() {
            return false;
        }
        let t = &self.tracks[self.track_at(lba)];
        if lba >= t.first {
            let at = t.offset + (lba - t.first) as u64 * t.stride as u64;
            let ok = match t.form {
                Form::Raw => self.sources[t.source].read(at, out),
                Form::Swapped => {
                    let ok = self.sources[t.source].read(at, out);
                    out.chunks_exact_mut(2).for_each(|p| p.swap(0, 1));
                    ok
                }
                Form::Cooked => {
                    header(lba, out);
                    self.sources[t.source].read(at, &mut out[16..2064])
                }
                Form::Headless => {
                    header(lba, out);
                    self.sources[t.source].read(at, &mut out[16..])
                }
            };
            return ok;
        }
        if t.kind == Kind::Data {
            header(lba, out);
        }
        true
    }

    /// The 2048 data bytes of a sector.
    pub fn data(&self, lba: i32) -> Option<[u8; 2048]> {
        let mut s = [0; SECTOR];
        if lba < 0 || !self.read(lba, &mut s) || s[..12] != SYNC {
            return None;
        }
        let from = if s[15] == 1 { 16 } else { 24 };
        s[from..from + 2048].try_into().ok()
    }

    /// Subchannel Q's position data: track, index, time in the track, a zero, and time on the disc, in BCD.
    pub fn subq(&self, lba: i32) -> [u8; 10] {
        let control = |k| if k == Kind::Data { 0x41 } else { 0x01 };
        let abs = msf(lba).map(bcd);
        if lba >= self.end() {
            let r = msf(lba - self.end() - 150).map(bcd);
            return [control(self.tracks.last().unwrap().kind), 0xAA, 1, r[0], r[1], r[2], 0, abs[0], abs[1], abs[2]];
        }
        let t = &self.tracks[self.track_at(lba)];
        let index = (lba >= t.start) as u8;
        // In the gap, time runs down to the start.
        let r = msf((lba - t.start).abs() - 150).map(bcd);
        [control(t.kind), bcd(t.number), index, r[0], r[1], r[2], 0, abs[0], abs[1], abs[2]]
    }

    pub fn is_audio(&self, lba: i32) -> bool {
        self.tracks[self.track_at(lba)].kind == Kind::Audio
    }

    // MARK: ISO 9660

    pub fn root(&self) -> Option<Entry> {
        let pvd = self.data(16)?;
        if &pvd[1..6] != b"CD001" {
            return None;
        }
        entry(&pvd[156..190])
    }

    pub fn list(&self, dir: &Entry) -> Vec<Entry> {
        let mut out = Vec::new();
        for s in 0..dir.size.div_ceil(2048).min(256) {
            let Some(d) = self.data(dir.lba + s as i32) else { break };
            let mut at = 0;
            while at < 2048 && d[at] != 0 {
                let end = at + d[at] as usize;
                match d.get(at..end).and_then(entry) {
                    // (The first two are the directory itself and its parent.)
                    Some(e) if !matches!(e.name.as_bytes(), [0] | [1]) => out.push(e),
                    _ => {}
                }
                at = end;
            }
        }
        out
    }

    /// The directory a directory's in.
    pub fn parent(&self, dir: &Entry) -> Option<Entry> {
        let d = self.data(dir.lba)?;
        let at = d[0] as usize;
        entry(d.get(at..at + d[at] as usize)?)
    }

    /// A file, by a path such as `DATA\LEVEL1.BIN`. Case and `;1` don't matter.
    pub fn find(&self, path: &str) -> Option<Entry> {
        let mut at = self.root()?;
        for part in path.split(['\\', '/']).filter(|p| !p.is_empty()) {
            let part = part.split(';').next().unwrap();
            at = self.list(&at).into_iter().find(|e| e.name.eq_ignore_ascii_case(part))?;
        }
        Some(at)
    }

    pub fn file(&self, e: &Entry) -> Vec<u8> {
        let mut out = Vec::with_capacity(e.size as usize);
        for s in 0..e.size.div_ceil(2048) {
            match self.data(e.lba + s as i32) {
                Some(d) => out.extend_from_slice(&d),
                None => break,
            }
        }
        out.truncate(e.size as usize);
        out
    }

    fn identify(&mut self) {
        if let Some(pvd) = self.data(16).filter(|p| &p[1..6] == b"CD001") {
            self.label = String::from_utf8_lossy(&pvd[40..72]).trim().to_string();
        }
        self.about = self.data(0).filter(|d| d.starts_with(b"SEGA SEGASATURN ")).map(|d| {
            let text = |a: usize, b: usize| String::from_utf8_lossy(&d[a..b]).split(|c: char| c.is_whitespace() || c == '\0').filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ");
            let first = self.root().and_then(|r| self.list(&r).into_iter().find(|e| !e.directory));
            About {
                maker: text(0x10, 0x20), serial: text(0x20, 0x2A), version: text(0x2A, 0x30), date: text(0x30, 0x38), areas: text(0x40, 0x50), controls: text(0x50, 0x60), title: text(0x60, 0xD0),
                first: first.map(|f| f.name), start: u32::from_be_bytes(d[0xF0..0xF4].try_into().unwrap()),
            }
        });
    }
}

/// Tracks that are all in one file, one after another.
fn whole(found: &[(u8, bool, i32)], end: i32, stride: usize, source: usize) -> Vec<Track> {
    found.iter().enumerate().map(|(i, (number, data, at))| Track {
        number: *number, kind: if *data { Kind::Data } else { Kind::Audio }, gap: if i == 0 { -150 } else { *at }, start: *at, end: found.get(i + 1).map_or(end, |n| n.2), source, offset: (*at).max(0) as u64 * stride as u64, first: *at, stride, form: Form::Raw,
    }).collect()
}

fn header(lba: i32, out: &mut Sector) {
    out[..12].copy_from_slice(&SYNC);
    out[12..15].copy_from_slice(&msf(lba).map(bcd));
    out[15] = 1;
}

fn entry(r: &[u8]) -> Option<Entry> {
    let n = *r.get(32)? as usize;
    let name = String::from_utf8_lossy(r.get(33..33 + n)?).split(';').next()?.to_string();
    let le = |a: usize| u32::from_le_bytes(r[a..a + 4].try_into().unwrap());
    Some(Entry { name, lba: le(2) as i32, size: le(10), directory: r[25] & 2 != 0 })
}

fn parse_msf(t: &str) -> Option<i32> {
    let mut p = t.trim().split(':').map(|n| n.parse::<i32>().ok());
    Some((p.next()?? * 60 + p.next()??) * 75 + p.next()??)
}

fn name(p: &Path) -> String {
    p.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

/// Where a WAV file's samples begin.
fn wave_data(f: &Source, len: u64) -> u64 {
    let n = len.min(4096) as usize;
    let mut head = vec![0; n];
    f.read(0, &mut head);
    let mut at = 12;
    while at + 8 <= n {
        if &head[at..at + 4] == b"data" {
            return at as u64 + 8;
        }
        at += 8 + u32::from_le_bytes(head[at + 4..at + 8].try_into().unwrap()) as usize;
    }
    44
}

/// Whether a file's a disc's, by what's in it: a .bin can be one, or a program.
pub fn looks_like(b: &[u8]) -> bool {
    b.starts_with(&SYNC) || b.starts_with(b"SEGA SEGASATURN ")
}

/// A disc that starts a program: what `build` makes when it's asked for an ISO.
/// It has none of Sega's own code in its first sectors, which a real console wants to see; our BIOS doesn't.
pub fn bootable(title: &str, program: &[u8], at: u32, start: u32) -> Vec<u8> {
    let name: String = title.to_uppercase().chars().filter(char::is_ascii_alphanumeric).collect();
    let mut b = vec![b' '; 0xE0];
    let mut put = |at: usize, long: usize, t: &str| for (i, c) in t.bytes().take(long).enumerate() { b[at + i] = c };
    put(0, 16, "SEGA SEGASATURN ");
    put(0x10, 16, "HOMEMADE");
    put(0x20, 10, &name);
    put(0x2A, 6, "V1.000");
    put(0x30, 8, "20260101");
    put(0x38, 8, "CD-1/1");
    put(0x40, 16, "JTUBKAEL");
    put(0x50, 16, "JA");
    put(0x60, 112, title);
    b.resize(0xE00, 0);
    b[0xE0..0xE4].copy_from_slice(&0x1000u32.to_be_bytes());
    b[0xF0..0xF4].copy_from_slice(&at.to_be_bytes());
    // Its first file's in by the time this runs: mov.l @(4,pc),r0; jmp @r0; nop; nop; and where to.
    b.extend([0xD0, 0x01, 0x40, 0x2B, 0, 9, 0, 9]);
    b.extend(start.to_be_bytes());
    build(&b, &[("0.BIN", program)])
}

/// A disc of files made here: an IP sector, then a file system with those files, the first of them first.
pub fn build(ip: &[u8], files: &[(&str, &[u8])]) -> Vec<u8> {
    let sectors = |n: usize| n.div_ceil(2048).max(1);
    let total = 20 + files.iter().map(|f| sectors(f.1.len())).sum::<usize>();
    let mut d = vec![0u8; total * 2048];
    d[..ip.len().min(16 * 2048)].copy_from_slice(&ip[..ip.len().min(16 * 2048)]);
    let record = |name: &[u8], at: usize, size: usize, directory: bool| {
        let mut r = vec![0u8; 33 + name.len() + (name.len() & 1 ^ 1)];
        r[0] = r.len() as u8;
        r[2..6].copy_from_slice(&(at as u32).to_le_bytes());
        r[6..10].copy_from_slice(&(at as u32).to_be_bytes());
        r[10..14].copy_from_slice(&(size as u32).to_le_bytes());
        r[14..18].copy_from_slice(&(size as u32).to_be_bytes());
        r[25] = (directory as u8) << 1;
        r[28] = 1;
        r[31] = 1;
        r[32] = name.len() as u8;
        r[33..33 + name.len()].copy_from_slice(name);
        r
    };
    let mut at = 20;
    let mut list = [record(&[0], 18, 2048, true), record(&[1], 18, 2048, true)].concat();
    for (n, b) in files {
        list.extend(record(format!("{n};1").as_bytes(), at, b.len(), false));
        d[at * 2048..at * 2048 + b.len()].copy_from_slice(b);
        at += sectors(b.len());
    }
    d[18 * 2048..18 * 2048 + list.len()].copy_from_slice(&list);
    let pvd = &mut d[16 * 2048..17 * 2048];
    pvd[0] = 1;
    pvd[1..6].copy_from_slice(b"CD001");
    pvd[6] = 1;
    pvd[80..84].copy_from_slice(&(total as u32).to_le_bytes());
    let root = record(&[0], 18, 2048, true);
    pvd[156..156 + root.len()].copy_from_slice(&root);
    d[17 * 2048] = 255;
    d[17 * 2048 + 1..17 * 2048 + 6].copy_from_slice(b"CD001");
    d
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sheets() {
        let d = std::env::temp_dir().join(format!("macsaturn-discs-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let mut ip = vec![0; 0x100];
        ip[..16].copy_from_slice(b"SEGA SEGASATURN ");
        ip[0x20..0x2A].copy_from_slice(b"T-0000G   ");
        ip[0x40..0x43].copy_from_slice(b"JUE");
        ip[0x60..0x68].copy_from_slice(b"A  TITLE");
        ip[0xF0..0xF4].copy_from_slice(&0x0600_4000u32.to_be_bytes());
        let iso = build(&ip, &[("FIRST.BIN", b"hello"), ("SECOND.DAT", &[7; 5000])]);
        std::fs::write(d.join("a.iso"), &iso).unwrap();
        let disc = Disc::open(&d.join("a.iso")).unwrap();
        let about = disc.about.clone().unwrap();
        assert_eq!((about.serial.as_str(), about.title.as_str(), about.first.as_deref(), about.start), ("T-0000G", "A TITLE", Some("FIRST.BIN"), 0x0600_4000));
        assert_eq!(disc.file(&disc.find("second.dat").unwrap()), [7; 5000]);
        assert_eq!((about.region(Region::Europe), About { areas: "J".into(), ..about }.region(Region::Europe)), (Region::Europe, Region::Japan));

        // The same as whole sectors, with ten of sound after it: by a CUE sheet, CloneCD's and Alcohol's.
        let data = Disc::from_bytes(iso).unwrap();
        let mut raw = vec![];
        let mut s = [0; SECTOR];
        for i in 0..data.end() {
            data.read(i, &mut s);
            raw.extend_from_slice(&s);
        }
        let n = data.end();
        raw.extend((0..10 * SECTOR).map(|i| i as u8));
        for f in ["b.bin", "c.img", "e.mdf"] {
            std::fs::write(d.join(f), &raw).unwrap();
        }
        std::fs::write(d.join("b.cue"), format!("FILE \"B.BIN\" BINARY\n TRACK 01 MODE1/2352\n  INDEX 01 00:00:00\n TRACK 02 AUDIO\n  INDEX 00 00:00:{n}\n  INDEX 01 00:00:{}\nFILE \"gone.wav\" WAVE\n TRACK 03 AUDIO\n  INDEX 01 00:00:00\n", n + 2)).unwrap();
        std::fs::write(d.join("c.ccd"), format!("[CloneCD]\nVersion=3\n[Entry 0]\nPoint=0xa2\nControl=0x00\nPLBA={}\n[Entry 1]\nPoint=0x01\nControl=0x04\nPLBA=0\n[Entry 2]\nPoint=0x02\nControl=0x00\nPLBA={n}\n", n + 10)).unwrap();
        let mut m = vec![0u8; 0x200];
        m[..16].copy_from_slice(b"MEDIA DESCRIPTOR");
        m[0x50] = 0x60;
        (m[0x6A], m[0x74]) = (2, 0x80);
        for (i, (mode, at, length)) in [(0xAAu8, 0, n), (0xA9, n, 10)].into_iter().enumerate() {
            let t = 0x80 + i * 0x50;
            (m[t], m[t + 4], m[t + 0x24]) = (mode, i as u8 + 1, at as u8);
            m[t + 12..t + 14].copy_from_slice(&(0x180 + i as u16 * 8).to_le_bytes());
            m[t + 0x10..t + 0x12].copy_from_slice(&2352u16.to_le_bytes());
            m[t + 0x28..t + 0x30].copy_from_slice(&(at as u64 * 2352).to_le_bytes());
            m[0x184 + i * 8] = length as u8;
        }
        std::fs::write(d.join("e.mds"), &m).unwrap();
        for f in ["b.cue", "c.ccd", "c.img", "e.mds", "e.mdf"] {
            let disc = Disc::open(&d.join(f)).unwrap();
            assert_eq!((disc.tracks.len(), disc.end(), disc.is_audio(n + 3), disc.is_audio(n - 1)), (2, n + 10, true, false), "{f}");
            assert!(disc.read(n + 1, &mut s) && s[..] == raw[(n as usize + 1) * SECTOR..(n as usize + 2) * SECTOR], "{f}");
            assert!(disc.about.is_some() && disc.find("FIRST.BIN").is_some());
        }
        // And as a CHD, uncompressed: hunks of eight sectors, each with 96 bytes more, tracks filled up to four, and sound the other way round.
        let (unit, pad) = (SECTOR + 96, |n: i32| (n + 3) / 4 * 4);
        let mut frames = vec![0u8; ((pad(n) + pad(10) + 7) / 8 * 8) as usize * unit];
        for i in 0..n + 10 {
            let to = if i < n { i } else { pad(n) + i - n } as usize * unit;
            frames[to..to + SECTOR].copy_from_slice(&raw[i as usize * SECTOR..][..SECTOR]);
            if i >= n {
                frames[to..to + SECTOR].chunks_exact_mut(2).for_each(|w| w.swap(0, 1));
            }
        }
        let (hunk, hunks) = (8 * unit, frames.len() / (8 * unit));
        let notes: Vec<u8> = [(1, "MODE1_RAW", n), (2, "AUDIO", 10)].iter().flat_map(|(t, kind, n)| {
            let text = format!("TRACK:{t} TYPE:{kind} SUBTYPE:NONE FRAMES:{n} PREGAP:0 PGTYPE:MODE1 PGSUB:RW POSTGAP:0\0");
            let next = if *t == 1 { 124 + 16 + text.len() as u64 } else { 0 };
            [b"CHT2", &(1u32 << 24 | text.len() as u32).to_be_bytes()[..], &next.to_be_bytes(), text.as_bytes()].concat()
        }).collect();
        let map = 124 + notes.len();
        let start = (map + hunks * 4).div_ceil(hunk);
        let mut chd = [b"MComprHD", &124u32.to_be_bytes()[..], &5u32.to_be_bytes(), &[0; 16], &(frames.len() as u64).to_be_bytes(), &(map as u64).to_be_bytes(), &124u64.to_be_bytes(), &(hunk as u32).to_be_bytes(), &(unit as u32).to_be_bytes(), &[0; 60]].concat();
        chd.extend(notes);
        (0..hunks).for_each(|i| chd.extend(((start + i) as u32).to_be_bytes()));
        chd.resize(start * hunk, 0);
        chd.extend(frames);
        std::fs::write(d.join("f.chd"), chd).unwrap();
        let disc = Disc::open(&d.join("f.chd")).unwrap();
        assert_eq!((disc.tracks.len(), disc.end(), disc.is_audio(n + 3)), (2, n + 10, true));
        for i in 0..n + 10 {
            assert!(disc.read(i, &mut s) && s[..] == raw[i as usize * SECTOR..][..SECTOR], "sector {i}");
        }
        // All in a ZIP, without compression.
        let (mut z, mut list, mut count) = (Vec::<u8>::new(), Vec::<u8>::new(), 0u16);
        for f in ["b.cue", "B.BIN"] {
            let b = std::fs::read(d.join(f)).or_else(|_| std::fs::read(d.join(f.to_lowercase()))).unwrap();
            let (at, n) = (z.len() as u32, (b.len() as u32).to_le_bytes());
            let title = format!("a folder/{f}");
            z.extend(b"PK\x03\x04\x0A\0\0\0\0\0\0\0\0\0\0\0\0\0");
            [&n[..], &n, &(title.len() as u16).to_le_bytes(), &[0; 2], title.as_bytes(), &b].iter().for_each(|p| z.extend(*p));
            list.extend(b"PK\x01\x02\x0A\0\x0A\0\0\0\0\0\0\0\0\0\0\0\0\0");
            [&n[..], &n, &(title.len() as u16).to_le_bytes(), &[0; 12], &at.to_le_bytes(), title.as_bytes()].iter().for_each(|p| list.extend(*p));
            count += 1;
        }
        let (at, size) = ((z.len() as u32).to_le_bytes(), (list.len() as u32).to_le_bytes());
        z.extend(list);
        z.extend(b"PK\x05\x06\0\0\0\0");
        [&count.to_le_bytes()[..], &count.to_le_bytes(), &size, &at, &[0; 2]].iter().for_each(|p| z.extend(*p));
        std::fs::write(d.join("z.zip"), z).unwrap();
        let (a, b) = (Disc::open(&d.join("z.zip")).unwrap(), Disc::open(&d.join("b.cue")).unwrap());
        assert_eq!((a.tracks.len(), a.end(), a.data(16)), (b.tracks.len(), b.end(), b.data(16)));
        std::fs::remove_dir_all(&d).unwrap();
    }
}
