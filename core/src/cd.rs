//! The CD block: a drive with a computer of its own, which takes commands in
//! four registers, reads sectors into 200 buffers, and sorts them on the way
//! by 24 filters into 24 partitions. Its own program isn't run: this does
//! what its commands do.
//!
//! What's here is from the documents about those commands. There's no MPEG card.

use std::sync::Arc;
use crate::disc::{Disc, Entry, Kind, SECTOR, Sector, msf, unbcd};
use crate::state::{State, Sync};
use crate::sync_fields;
use std::collections::VecDeque;

pub const CMOK: u16 = 1;
pub const DRDY: u16 = 2;
pub const CSCT: u16 = 4;
pub const BFUL: u16 = 8;
pub const PEND: u16 = 0x10;
pub const DCHG: u16 = 0x20;
pub const ESEL: u16 = 0x40;
pub const EHST: u16 = 0x80;
pub const ECPY: u16 = 0x100;
pub const EFLS: u16 = 0x200;
pub const SCDQ: u16 = 0x400;
pub const HIRQ: [&str; 14] = ["CMOK", "DRDY", "CSCT", "BFUL", "PEND", "DCHG", "ESEL", "EHST", "ECPY", "EFLS", "SCDQ", "MPED", "MPCM", "MPST"];

const PAUSE: u8 = 1;
const STANDBY: u8 = 2;
const PLAY: u8 = 3;
const SEEK: u8 = 4;
const OPEN: u8 = 6;
const NO_DISC: u8 = 7;
const STATUS: [&str; 11] = ["busy", "paused", "stopped", "playing", "seeking", "scanning", "open", "no disc", "retrying", "error", "failed"];

const BUFFERS: usize = 200;
const NOWHERE: u8 = 0xFF;

#[derive(Clone, Default)]
pub struct Filter {
    pub from: u32,
    pub count: u32,
    /// File and channel; and for the submode and coding, which bits matter and what they should be.
    pub file: u8,
    pub channel: u8,
    pub mask: [u8; 2],
    pub value: [u8; 2],
    pub mode: u8,
    /// A partition for those that pass, and another filter for those that don't.
    pub yes: u8,
    pub no: u8,
}
sync_fields!(Filter { from, count, file, channel, mask, value, mode, yes, no });

#[derive(Clone)]
pub struct Block {
    pub fad: u32,
    data: Box<Sector>,
}
impl Default for Block {
    fn default() -> Self {
        Block { fad: 0, data: Box::new([0; SECTOR]) }
    }
}
impl Sync for Block {
    fn sync(&mut self, s: &mut State) {
        self.fad.sync(s);
        s.bytes(&mut self.data[..]);
    }
}
impl Block {
    /// File, channel, submode and coding, if it has them.
    fn sub(&self) -> [u8; 4] {
        if self.data[15] == 2 { [self.data[16], self.data[17], self.data[18], self.data[19]] } else { [0; 4] }
    }
    /// The part that's wanted, by the length that's been set.
    fn part(&self, length: u8) -> &[u8] {
        match length {
            0 if self.data[15] == 2 && self.data[18] & 0x20 != 0 => &self.data[24..2348],
            0 if self.data[15] == 2 => &self.data[24..2072],
            0 => &self.data[16..2064],
            1 => &self.data[16..],
            2 => &self.data[12..],
            _ => &self.data[..],
        }
    }
}

#[derive(Clone, Default)]
struct FileInfo {
    fad: u32,
    size: u32,
    attributes: u8,
    directory: bool,
}
sync_fields!(FileInfo { fad, size, attributes, directory });

pub struct CdBlock {
    pub disc: Option<Arc<Disc>>,
    pub open: bool,
    pub hirq: u16,
    pub mask: u16,
    /// What's been written to CR1 to CR4, and what they answer.
    pub given: [u16; 4],
    pub answer: [u16; 4],
    written: u8,
    /// It's answered, and that hasn't been read yet.
    unread: bool,
    /// When there's a command to be done, and when there's something else to do.
    command_at: u64,
    pub drive_at: u64,

    pub status: u8,
    pub fad: u32,
    end: u32,
    begin: u32,
    repeat: u8,
    repeats: u8,
    /// Where it's got to be before it plays, or stops there.
    then: u8,
    /// It was reading when the buffers filled up.
    full: bool,
    double: bool,
    /// Reading a file, or a directory: it says so at the end.
    file: bool,

    pub filters: Vec<Filter>,
    pub partitions: Vec<Vec<Block>>,
    /// Which filter the drive's connected to, and which partition the last sector went to.
    pub to: u8,
    last: u8,
    get_length: u8,
    put_length: u8,
    size: u32,
    found: (u16, u8, u32),

    /// What's going out of the data port, or what's come in; how far through it; and what's to happen after.
    port: Vec<u8>,
    port_at: usize,
    port_words: u32,
    putting: Option<(u8, u32)>,
    dropping: (u8, u32, u32),
    has_port: bool,

    files: Vec<FileInfo>,
    first_file: u32,
    authentic: u16,
    /// Music on its way to the SCSP.
    pub music: VecDeque<[i16; 2]>,
    pub sectors: u64,
    pub commands: u64,
    pub last_command: u8,
    /// How many times faster than a real drive: for the impatient.
    pub speed: u32,
}

impl Sync for CdBlock {
    fn sync(&mut self, s: &mut State) {
        self.open.sync(s);
        self.hirq.sync(s);
        self.mask.sync(s);
        self.given.sync(s);
        self.answer.sync(s);
        self.written.sync(s);
        self.unread.sync(s);
        self.command_at.sync(s);
        self.drive_at.sync(s);
        self.status.sync(s);
        self.fad.sync(s);
        self.end.sync(s);
        self.begin.sync(s);
        self.repeat.sync(s);
        self.repeats.sync(s);
        self.then.sync(s);
        self.full.sync(s);
        self.double.sync(s);
        self.file.sync(s);
        self.filters.iter_mut().for_each(|f| f.sync(s));
        self.partitions.iter_mut().for_each(|p| s.list(p, BUFFERS));
        self.to.sync(s);
        self.last.sync(s);
        self.get_length.sync(s);
        self.put_length.sync(s);
        self.size.sync(s);
        (self.found.0.sync(s), self.found.1.sync(s), self.found.2.sync(s));
        s.vec(&mut self.port, BUFFERS * SECTOR + 4096);
        self.port_at.sync(s);
        self.port_words.sync(s);
        self.putting.sync(s);
        (self.dropping.0.sync(s), self.dropping.1.sync(s), self.dropping.2.sync(s));
        self.has_port.sync(s);
        s.list(&mut self.files, 256);
        self.first_file.sync(s);
        self.authentic.sync(s);
        s.deque(&mut self.music, 8192);
        self.sectors.sync(s);
        self.commands.sync(s);
        self.last_command.sync(s);
    }
}

impl CdBlock {
    pub fn new() -> CdBlock {
        CdBlock {
            disc: None, open: false, hirq: 0, mask: 0, given: [0; 4], answer: [0; 4], written: 0, unread: false, command_at: u64::MAX, drive_at: 0, status: NO_DISC, fad: 150, end: 0, begin: 0, repeat: 0, repeats: 0, then: PAUSE, full: false, double: true,
            file: false, filters: (0..24).map(|i| Filter { yes: i, no: NOWHERE, ..Default::default() }).collect(), partitions: vec![vec![]; 24], to: NOWHERE, last: NOWHERE, get_length: 0, put_length: 0, size: 0, found: (0, 0, 0), port: vec![], port_at: 0,
            port_words: 0, putting: None, dropping: (NOWHERE, 0, 0), has_port: false, files: vec![], first_file: 2, authentic: 0, music: VecDeque::new(), sectors: 0, commands: 0, last_command: 0, speed: 1,
        }
    }
    /// The disc stays where it is.
    pub fn reset(&mut self, now: u64) {
        let (disc, open, speed) = (self.disc.take(), self.open, self.speed);
        *self = CdBlock { disc, open, speed, ..CdBlock::new() };
        self.status = if open { OPEN } else if self.disc.is_some() { PAUSE } else { NO_DISC };
        self.hirq = 0xFC1;
        // It says who it is until it's told something.
        self.answer = [0x0043, 0x4442, 0x4C4F, 0x434B];
        self.drive_at = now;
    }
    pub fn insert(&mut self, disc: Option<Arc<Disc>>) {
        self.disc = disc;
        self.open = false;
        self.status = if self.disc.is_some() { PAUSE } else { NO_DISC };
        self.fad = 150;
        self.end = 0;
        self.full = false;
        self.authentic = 0;
        self.files.clear();
        self.music.clear();
        self.hirq |= DCHG;
    }
    pub fn open(&mut self) {
        self.insert(None);
        self.open = true;
        self.status = OPEN;
    }
    pub fn status(&self) -> &'static str {
        STATUS[(self.status as usize).min(10)]
    }
    pub fn next(&self) -> u64 {
        self.command_at.min(self.drive_at)
    }
    pub fn asking(&self) -> bool {
        self.hirq & self.mask != 0
    }
    pub fn free(&self) -> usize {
        BUFFERS - self.partitions.iter().map(Vec::len).sum::<usize>().min(BUFFERS)
    }

    // MARK: Its registers

    pub fn read(&mut self, a: u32) -> u16 {
        match a & 0x3C {
            8 => self.hirq,
            0xC => self.mask,
            r @ (0x18 | 0x1C | 0x20 | 0x24) => {
                if r == 0x24 {
                    self.unread = false;
                }
                self.answer[(r as usize - 0x18) / 4]
            }
            0 => self.take(),
            _ => 0,
        }
    }
    pub fn look(&self, a: u32) -> u16 {
        match a & 0x3C { 8 => self.hirq, 0xC => self.mask, r @ (0x18 | 0x1C | 0x20 | 0x24) => self.answer[(r as usize - 0x18) / 4], _ => 0 }
    }
    pub fn write(&mut self, a: u32, v: u16, now: u64) {
        match a & 0x3C {
            8 => self.hirq &= v,
            0xC => self.mask = v,
            r @ (0x18 | 0x1C | 0x20 | 0x24) => {
                let i = (r as usize - 0x18) / 4;
                self.given[i] = v;
                self.written |= 1 << i;
                if self.written == 15 {
                    self.written = 0;
                    self.command_at = now + 1800;
                }
            }
            0 => self.put(v),
            _ => {}
        }
    }

    /// Two bytes out of the data port.
    fn take(&mut self) -> u16 {
        let v = match self.port.get(self.port_at..self.port_at + 2) { Some(b) if self.putting.is_none() => (b[0] as u16) << 8 | b[1] as u16, _ => return 0 };
        self.port_at += 2;
        self.port_words += 1;
        v
    }
    /// And two in, for sectors that a program's making itself.
    fn put(&mut self, v: u16) {
        if self.putting.is_some() && self.port.len() < BUFFERS * SECTOR {
            self.port.extend(v.to_be_bytes());
            self.port_words += 1;
        }
    }

    // MARK: Time

    pub fn run(&mut self, now: u64, hz: u64) {
        if now >= self.command_at {
            self.command_at = u64::MAX;
            let from = self.fad;
            self.command();
            self.commands += 1;
            if self.status == SEEK && matches!(self.last_command, 0x10 | 0x11 | 0x74) {
                // (Further takes longer.)
                self.drive_at = now + self.seek_time(from, hz);
            }
            self.unread = true;
        }
        while now >= self.drive_at {
            self.drive_at += self.drive(hz).max(1);
        }
    }

    fn sector_time(&self, hz: u64) -> u64 {
        // (Music's always at the speed it's meant to be heard.)
        if self.audio() { hz / 75 } else { hz / if self.double { 150 } else { 75 } / self.speed as u64 }
    }
    fn audio(&self) -> bool {
        self.disc.as_ref().is_some_and(|d| d.is_audio(self.fad as i32 - 150))
    }

    /// The drive's next move; how long until the one after.
    fn drive(&mut self, hz: u64) -> u64 {
        self.hirq |= SCDQ;
        let mut wait = hz / 60;
        match self.status {
            SEEK => {
                self.status = self.then;
                wait = self.sector_time(hz);
            }
            PLAY => {
                if self.fad >= self.end {
                    self.finish();
                } else {
                    wait = self.sector_time(hz);
                    if self.sector() {
                        self.fad += 1;
                        self.sectors += 1;
                        self.full = false;
                        if self.fad >= self.end {
                            self.finish();
                        }
                    } else {
                        // Nowhere to put it: it waits, going round and round.
                        self.full = true;
                        self.hirq |= BFUL;
                    }
                }
            }
            _ => {}
        }
        if !self.unread && self.command_at == u64::MAX && self.written == 0 {
            self.report(0x20);
        }
        wait
    }

    /// It's got to the end of what it was to play.
    fn finish(&mut self) {
        if self.repeats != 0 && self.repeat < 15 {
            self.repeats -= 1;
        }
        if self.repeat == 15 || self.repeats != 0 {
            self.fad = self.begin;
            return;
        }
        self.status = PAUSE;
        self.hirq |= PEND;
        if std::mem::take(&mut self.file) {
            self.hirq |= EFLS;
        }
    }

    /// Reads the sector it's over. False if there's no room.
    fn sector(&mut self) -> bool {
        let Some(disc) = &self.disc else { return true };
        let lba = self.fad as i32 - 150;
        let mut b = Block { fad: self.fad, ..Default::default() };
        if disc.is_audio(lba) {
            disc.read(lba, &mut b.data);
            if self.music.len() < 4096 {
                self.music.extend(b.data.chunks_exact(4).map(|c| [i16::from_le_bytes([c[0], c[1]]), i16::from_le_bytes([c[2], c[3]])]));
            }
            return true;
        }
        if self.free() == 0 {
            return false;
        }
        disc.read(lba, &mut b.data);
        self.sort(b, self.to);
        true
    }

    /// Sends a sector through the filters to wherever it belongs.
    fn sort(&mut self, b: Block, mut to: u8) {
        for _ in 0..24 {
            let Some(f) = self.filters.get(to as usize) else { return };
            let [file, channel, mode, coding] = b.sub();
            let mut ok = true;
            if f.mode & 1 != 0 { ok &= file == f.file }
            if f.mode & 2 != 0 { ok &= channel == f.channel }
            if f.mode & 4 != 0 { ok &= mode & f.mask[0] == f.value[0] }
            if f.mode & 8 != 0 { ok &= coding & f.mask[1] == f.value[1] }
            if f.mode & 0x10 != 0 { ok = !ok }
            if f.mode & 0x40 != 0 { ok &= (f.from..f.from + f.count).contains(&b.fad) }
            if ok {
                if let Some(p) = self.partitions.get_mut(f.yes as usize) {
                    self.last = f.yes;
                    p.push(b);
                    self.hirq |= CSCT;
                }
                return;
            }
            to = f.no;
        }
    }

    /// Off to somewhere else on the disc: further takes longer.
    fn seek(&mut self, to: u32, then: u8) {
        self.fad = to;
        self.then = then;
        self.status = SEEK;
        self.full = false;
        if then != PLAY {
            self.music.clear();
        }
    }
    /// How long that is. (Called with where it was.)
    fn seek_time(&self, from: u32, hz: u64) -> u64 {
        let far = from.abs_diff(self.fad) as f64 / 333_000.0;
        let ms = if far == 0.0 { 5.0 } else { 40.0 + 200.0 * far.sqrt() };
        (ms / 1000.0 * hz as f64) as u64 / self.speed as u64
    }

    // MARK: Commands

    fn report(&mut self, flags: u8) {
        let mut status = self.status;
        if self.status == PLAY && self.full {
            status = PAUSE;
        }
        self.answer[0] = ((status | flags) as u16) << 8;
        let Some(d) = self.disc.as_ref().filter(|_| self.status < OPEN) else {
            self.answer[1..].fill(0xFFFF);
            self.answer[0] |= 0xFF;
            return;
        };
        let q = d.subq(self.fad as i32 - 150);
        let data = q[0] & 0x40 != 0;
        self.answer[0] |= (data as u16) << 7 | (self.repeat.saturating_sub(self.repeats) & 15) as u16;
        self.answer[1] = (q[0] as u16) << 8 | if q[1] == 0xAA { 0xAA } else { unbcd(q[1]) } as u16;
        self.answer[2] = (q[2] as u16) << 8 | (self.fad >> 16) as u16;
        self.answer[3] = self.fad as u16;
    }
    fn reply(&mut self, low: u16, rest: [u16; 3]) {
        self.answer = [(self.status as u16) << 8 | low & 255, rest[0], rest[1], rest[2]];
    }
    fn refuse(&mut self) {
        self.report(0);
        self.answer[0] = 0xFF00;
    }
    /// Try again: it isn't ready.
    fn wait(&mut self) {
        self.report(0x80);
    }
    /// Something for the data port.
    fn offer(&mut self, b: Vec<u8>) {
        self.port = b;
        self.port_at = 0;
        self.port_words = 0;
        self.putting = None;
        self.dropping = (NOWHERE, 0, 0);
        self.has_port = true;
        self.hirq |= DRDY;
    }

    fn command(&mut self) {
        let [c1, c2, c3, c4] = self.given;
        let code = (c1 >> 8) as u8;
        self.last_command = code;
        let low = (c1 & 255) as u8;
        // A partition or filter's number's usually here, and a number that's across two of them.
        let (which, fad3) = ((c3 >> 8) as usize, ((c3 & 255) as u32) << 16 | c4 as u32);
        let fad1 = ((c1 & 255) as u32) << 16 | c2 as u32;
        let selectors = which < 24;
        match code {
            0x00 => self.report(0),
            // (No MPEG card; and a drive of the second sort.)
            0x01 => self.reply(0, [0x0002, 0, 0x0600]),
            0x02 => {
                let toc = self.toc();
                self.offer(toc);
                self.reply(0, [204, 0, 0]);
            }
            0x03 => {
                let end = self.disc.as_ref().map_or(0xFF_FFFF, |d| d.end() as u32 + 150);
                match low { 0 => self.reply(0, [0, 0x100 | (end >> 16) as u16, end as u16]), 1 => self.reply(0, [0, 0x100, 0]), _ => self.reply(0, [0, 0xFFFF, 0xFFFF]) }
            }
            0x04 => {
                if low & 1 != 0 {
                    self.partitions.iter_mut().for_each(Vec::clear);
                    self.has_port = false;
                    self.file = false;
                }
                if low & 0x80 == 0 {
                    self.double = low & 0x10 == 0;
                }
                if self.status < OPEN {
                    self.status = PAUSE;
                    self.fad = 150;
                    self.end = 0;
                }
                self.hirq |= ESEL | EFLS | ECPY | EHST;
                self.report(0);
            }
            0x05 => {
                self.report(0);
            }
            0x06 => {
                let words = if self.has_port { self.port_words } else { 0xFF_FFFF };
                self.end_transfer();
                self.reply((words >> 16) as u16, [words as u16, 0, 0]);
                self.hirq |= EHST;
            }
            0x10 => {
                self.play(fad1, fad3, (c3 >> 8) as u8);
                self.report(0);
            }
            0x11 => {
                match fad1 {
                    0xFF_FFFF => if self.status < OPEN { self.status = PAUSE; self.music.clear() },
                    0 => if self.status < OPEN { self.status = STANDBY; self.fad = 150; self.music.clear() },
                    to => if self.status < OPEN {
                        let to = self.place(to, true);
                        self.seek(to, PAUSE);
                    },
                }
                self.end = 0;
                self.report(0);
            }
            0x12 => self.report(0),
            0x20 => {
                let d = self.subcode(low);
                let words = d.len() as u16 / 2;
                if low < 2 {
                    self.offer(d);
                    self.reply(0, [words, 0, 0]);
                } else {
                    self.refuse();
                }
            }
            0x30 => { self.to = which as u8; self.selected() }
            0x31 => self.reply(0, [0, (self.to as u16) << 8, 0]),
            0x32 => self.reply(0, [0, (self.last as u16) << 8, 0]),
            0x40 if selectors => { let f = &mut self.filters[which]; (f.from, f.count) = (fad1, fad3); self.selected() }
            0x41 if selectors => { let f = &self.filters[which]; let (a, b) = (f.from, f.count); self.reply((a >> 16) as u16, [a as u16, (which as u16) << 8 | (b >> 16) as u16, b as u16]) }
            0x42 if selectors => {
                let f = &mut self.filters[which];
                (f.channel, f.file) = (low, c3 as u8);
                (f.mask, f.value) = (c2.to_be_bytes(), c4.to_be_bytes());
                self.selected()
            }
            0x43 if selectors => { let f = self.filters[which].clone(); self.reply(f.channel as u16, [u16::from_be_bytes(f.mask), f.file as u16, u16::from_be_bytes(f.value)]) }
            0x44 if selectors => {
                let f = &mut self.filters[which];
                if low & 0x80 != 0 { *f = Filter { yes: f.yes, no: f.no, ..Default::default() } } else { f.mode = low }
                self.selected()
            }
            0x45 if selectors => { let m = self.filters[which].mode; self.reply(m as u16, [0; 3]) }
            0x46 if selectors => {
                let f = &mut self.filters[which];
                if low & 1 != 0 { f.yes = (c2 >> 8) as u8 }
                if low & 2 != 0 { f.no = c2 as u8 }
                self.selected()
            }
            0x47 if selectors => { let f = &self.filters[which]; let v = (f.yes as u16) << 8 | f.no as u16; self.reply(0, [v, 0, 0]) }
            0x48 => {
                if low == 0 {
                    if selectors { self.partitions[which].clear() }
                } else {
                    if low & 4 != 0 { self.partitions.iter_mut().for_each(Vec::clear) }
                    for (i, f) in self.filters.iter_mut().enumerate() {
                        if low & 0x10 != 0 { *f = Filter { yes: f.yes, no: f.no, ..Default::default() } }
                        if low & 0x40 != 0 { f.yes = i as u8 }
                        if low & 0x80 != 0 { f.no = NOWHERE }
                    }
                    if low & 0x20 != 0 { self.to = NOWHERE }
                }
                self.selected()
            }
            0x50 => self.reply(0, [self.free() as u16, 24 << 8, BUFFERS as u16]),
            0x51 if selectors => { let n = self.partitions[which].len() as u16; self.reply(0, [0, 0, n]) }
            0x52 if selectors => match self.range(which, c2, c4) {
                Some((a, n)) => {
                    self.size = self.partitions[which][a..a + n].iter().map(|b| b.part(self.get_length).len() as u32 / 2).sum();
                    self.selected()
                }
                None => self.wait(),
            },
            0x53 => { let n = self.size; self.reply((n >> 16) as u16, [n as u16, 0, 0]) }
            0x54 if selectors => match self.partitions[which].get(c2 as usize) {
                Some(b) => { let (f, [file, channel, mode, coding]) = (b.fad, b.sub()); self.reply((f >> 16) as u16, [f as u16, (file as u16) << 8 | channel as u16, (mode as u16) << 8 | coding as u16]) }
                None => self.refuse(),
            },
            0x55 if selectors => {
                // The one that's nearest, without going past.
                let best = self.partitions[which].iter().enumerate().skip(c2 as usize).filter(|(_, b)| b.fad <= fad3).max_by_key(|(_, b)| b.fad).map(|(i, b)| (i as u16, b.fad));
                let (i, f) = best.unwrap_or((0xFFFF, 0));
                self.found = (i, which as u8, f);
                self.selected()
            }
            0x56 => { let (i, p, f) = self.found; self.reply(0, [i, (p as u16) << 8 | (f >> 16) as u16, f as u16]) }
            0x60 => {
                if low != 0xFF { self.get_length = low & 3 }
                if c2 >> 8 != 0xFF { self.put_length = (c2 >> 8) as u8 & 3 }
                self.selected()
            }
            0x61 | 0x63 if selectors => match self.range(which, c2, c4) {
                Some((a, n)) => {
                    let mut out = Vec::with_capacity(n * 2048);
                    self.partitions[which][a..a + n].iter().for_each(|b| out.extend_from_slice(b.part(self.get_length)));
                    self.offer(out);
                    if code == 0x63 {
                        self.dropping = (which as u8, a as u32, n as u32);
                    }
                    self.report(0);
                    self.hirq |= EHST;
                }
                None => self.wait(),
            },
            0x62 if selectors => match self.range(which, c2, c4) {
                Some((a, n)) => {
                    self.partitions[which].drain(a..a + n);
                    self.report(0);
                    self.hirq |= EHST;
                }
                None => self.wait(),
            },
            0x64 if selectors => {
                if self.free() < c4 as usize {
                    self.wait();
                } else {
                    self.offer(vec![]);
                    self.putting = Some((which as u8, c4 as u32));
                    self.report(0);
                }
            }
            0x65 | 0x66 if selectors => match self.range(which, c2, c4) {
                Some((a, n)) if code == 0x66 || self.free() >= n => {
                    let all: Vec<Block> = if code == 0x66 { self.partitions[which].drain(a..a + n).collect() } else { self.partitions[which][a..a + n].to_vec() };
                    let was = self.hirq & CSCT;
                    all.into_iter().for_each(|b| self.sort(b, low));
                    self.hirq = self.hirq & !CSCT | was | ECPY;
                    self.report(0);
                }
                _ => self.wait(),
            },
            0x67 => self.reply(0, [0; 3]),
            0x70 | 0x71 => {
                let ok = self.directory(if fad3 == 0xFF_FFFF { None } else { Some(fad3) }, code == 0x71);
                if ok { self.report(0) } else { self.refuse() }
                self.hirq |= EFLS;
            }
            0x72 => {
                if self.files.is_empty() {
                    self.wait();
                } else {
                    let n = self.files.len() as u16 - 2;
                    let first = self.first_file;
                    self.reply(0, [n, 0x100 | (first >> 16) as u16, first as u16]);
                }
            }
            0x73 => {
                let one = |f: &FileInfo, out: &mut Vec<u8>| {
                    out.extend(f.fad.to_be_bytes());
                    out.extend(f.size.to_be_bytes());
                    out.extend([0, 0, 0, f.attributes]);
                };
                let mut out = vec![];
                if fad3 == 0xFF_FFFF {
                    (2..256).for_each(|i| one(self.files.get(i).unwrap_or(&FileInfo::default()), &mut out));
                } else if let Some(f) = self.info(fad3) {
                    one(f, &mut out);
                }
                if out.is_empty() {
                    self.refuse();
                } else {
                    let words = out.len() as u16 / 2;
                    self.offer(out);
                    self.reply(0, [words, 0, 0]);
                }
            }
            0x74 => match self.info(fad3).cloned() {
                Some(f) if selectors => {
                    self.to = which as u8;
                    let from = f.fad + fad1;
                    let count = f.size.div_ceil(2048).saturating_sub(fad1);
                    self.play(0x80_0000 | from, 0x80_0000 | count, 0);
                    self.file = true;
                    self.report(0);
                }
                _ => self.refuse(),
            },
            0x75 => {
                self.file = false;
                if self.status < OPEN { self.status = PAUSE }
                self.end = 0;
                self.hirq |= EFLS;
                self.report(0);
            }
            0xE0 => {
                // It looks at the wobbly ring round the edge. (A picture of a disc hasn't got one, but says what it is.)
                self.authentic = match &self.disc { Some(d) if d.about.is_some() => 4, Some(d) if d.tracks[0].kind == Kind::Audio => 1, Some(_) => 2, None => 0 };
                if self.status < OPEN { self.status = PAUSE }
                self.hirq |= EFLS | CSCT;
                self.report(0);
            }
            0xE1 => { let v = self.authentic; self.reply(0, [v, 0, 0]) }
            _ => self.refuse(),
        }
        self.hirq |= CMOK;
    }
    fn selected(&mut self) {
        self.report(0);
        self.hirq |= ESEL;
    }

    /// Which of a partition's sectors are meant, if they're there: FFFF's the last, or all the rest.
    fn range(&self, which: usize, from: u16, count: u16) -> Option<(usize, usize)> {
        let n = self.partitions[which].len();
        let a = if from == 0xFFFF { n.checked_sub(1)? } else { from as usize };
        let c = if count == 0xFFFF { n.checked_sub(a)? } else { count as usize };
        (n > 0 && a + c <= n).then_some((a, c))
    }

    fn end_transfer(&mut self) {
        let (p, a, n) = std::mem::replace(&mut self.dropping, (NOWHERE, 0, 0));
        if let Some(p) = self.partitions.get_mut(p as usize) {
            let (a, n) = (a as usize, n as usize);
            if a + n <= p.len() {
                p.drain(a..a + n);
            }
        }
        if let Some((p, n)) = self.putting.take() {
            let d = std::mem::take(&mut self.port);
            let (size, at) = [(2048, 16), (2336, 16), (2340, 12), (2352, 0)][self.put_length as usize & 3];
            for c in d.chunks_exact(size).take(n as usize) {
                let mut b = Block::default();
                b.data[15] = 1;
                b.data[at..at + size].copy_from_slice(c);
                if let Some(p) = self.partitions.get_mut(p as usize) {
                    p.push(b);
                }
            }
        }
        self.port.clear();
        self.has_port = false;
        self.hirq &= !DRDY;
    }

    /// Where a track, or a frame, is. `start` is whether it's the beginning of one that's wanted, or its end.
    fn place(&self, v: u32, start: bool) -> u32 {
        if v & 0x80_0000 != 0 {
            return v & 0xF_FFFF;
        }
        let Some(d) = &self.disc else { return 150 };
        let n = (v >> 8 & 255) as u8;
        let t = d.tracks.iter().find(|t| t.number == n).unwrap_or(if start { &d.tracks[0] } else { d.tracks.last().unwrap() });
        (if start { t.start } else { t.end }) as u32 + 150
    }
    fn play(&mut self, from: u32, to: u32, mode: u8) {
        if self.status >= OPEN {
            return;
        }
        self.file = false;
        let begin = if from == 0xFF_FFFF { self.fad } else { self.place(from, true) };
        if to != 0xFF_FFFF {
            // (A number of sectors, or the end of a track.)
            self.end = if to & 0x80_0000 != 0 { begin + (to & 0xF_FFFF) } else { self.place(if to == 0 { 0x6300 } else { to }, false) };
        }
        if mode & 0x7F != 0x7F {
            self.repeat = mode & 15;
            self.repeats = self.repeat;
        }
        self.begin = begin;
        if mode & 0x80 == 0 {
            self.seek(begin, PLAY);
        } else {
            self.status = PLAY;
        }
    }

    fn toc(&self) -> Vec<u8> {
        let mut v = vec![0xFF; 408];
        let Some(d) = &self.disc else { return v };
        let mut put = |i: usize, w: u32| v[i * 4..i * 4 + 4].copy_from_slice(&w.to_be_bytes());
        let control = |k: Kind| if k == Kind::Data { 0x41u32 } else { 1 };
        for t in &d.tracks {
            put(t.number as usize - 1, control(t.kind) << 24 | (t.start + 150) as u32);
        }
        let (a, z) = (&d.tracks[0], d.tracks.last().unwrap());
        put(99, control(a.kind) << 24 | (a.number as u32) << 16);
        put(100, control(z.kind) << 24 | (z.number as u32) << 16);
        put(101, control(z.kind) << 24 | (d.end() + 150) as u32);
        v
    }
    fn subcode(&self, kind: u8) -> Vec<u8> {
        if kind != 0 {
            return vec![0; 24];
        }
        self.disc.as_ref().map_or(vec![0; 10], |d| d.subq(self.fad as i32 - 150).to_vec())
    }

    // MARK: Files

    /// Makes a directory the one that's open. With `only`, it just goes on from a file in the same one.
    fn directory(&mut self, id: Option<u32>, only: bool) -> bool {
        let Some(d) = &self.disc else { return false };
        let Some(root) = d.root() else { return false };
        let at = match id {
            _ if only => match self.files.first() { Some(f) => Entry { name: String::new(), lba: f.fad as i32 - 150, size: f.size, directory: true }, None => root.clone() },
            None => root.clone(),
            Some(i) => match self.info(i) { Some(f) if f.directory => Entry { name: String::new(), lba: f.fad as i32 - 150, size: f.size, directory: true }, _ => return false },
        };
        let info = |e: &Entry| FileInfo { fad: (e.lba + 150) as u32, size: e.size, attributes: (e.directory as u8) << 1, directory: e.directory };
        let mut files = vec![info(&at), info(&d.parent(&at).unwrap_or(root))];
        let first = if only { id.unwrap_or(2).max(2) } else { 2 };
        files.extend(d.list(&at).iter().skip(first as usize - 2).take(254).map(info));
        self.files = files;
        self.first_file = first;
        true
    }
    fn info(&self, id: u32) -> Option<&FileInfo> {
        if id < 2 { self.files.get(id as usize) } else { self.files.get(id.checked_sub(self.first_file)? as usize + 2) }
    }

    pub fn time(&self) -> [u8; 3] {
        msf(self.fad as i32 - 150)
    }
}

/// What each command's for.
pub fn name(code: u8) -> &'static str {
    match code {
        0x00 => "Get status", 0x01 => "Get hardware info", 0x02 => "Get TOC", 0x03 => "Get session", 0x04 => "Initialise", 0x05 => "Open tray", 0x06 => "End data transfer", 0x10 => "Play", 0x11 => "Seek", 0x12 => "Scan", 0x20 => "Get subcode",
        0x30 => "Connect drive", 0x31 => "Get drive’s connection", 0x32 => "Get last partition", 0x40 => "Set filter range", 0x41 => "Get filter range", 0x42 => "Set filter subheader", 0x43 => "Get filter subheader", 0x44 => "Set filter mode", 0x45 => "Get filter mode",
        0x46 => "Connect filter", 0x47 => "Get filter’s connection", 0x48 => "Reset selector", 0x50 => "Get buffer size", 0x51 => "Get number of sectors", 0x52 => "Work out size", 0x53 => "Get size", 0x54 => "Get sector info", 0x55 => "Search for frame",
        0x56 => "Get what was found", 0x60 => "Set sector length", 0x61 => "Get sectors", 0x62 => "Delete sectors", 0x63 => "Get and delete sectors", 0x64 => "Put sectors", 0x65 => "Copy sectors", 0x66 => "Move sectors", 0x67 => "Get copy error",
        0x70 => "Change directory", 0x71 => "Read directory", 0x72 => "Get files in directory", 0x73 => "Get file info", 0x74 => "Read file", 0x75 => "Stop reading file", 0xE0 => "Check disc", 0xE1 => "Is it a Saturn disc", _ => "Unknown",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const HZ: u64 = 28_636_364;

    struct Rig {
        cd: CdBlock,
        now: u64,
    }
    impl Rig {
        fn new(files: &[(&str, &[u8])]) -> Rig {
            let mut ip = vec![0; 256];
            ip[..16].copy_from_slice(b"SEGA SEGASATURN ");
            let mut cd = CdBlock::new();
            cd.insert(Some(Arc::new(Disc::from_bytes(crate::disc::build(&ip, files)).unwrap())));
            cd.reset(0);
            Rig { cd, now: 0 }
        }
        fn go(&mut self, ms: u64) {
            let to = self.now + HZ * ms / 1000;
            while self.cd.next() <= to {
                self.now = self.cd.next().max(self.now);
                self.cd.run(self.now, HZ);
            }
            self.now = to;
        }
        fn ask(&mut self, c: [u16; 4]) -> [u16; 4] {
            self.cd.hirq = 0;
            (0..4).for_each(|i| self.cd.write(0x18 + i as u32 * 4, c[i], self.now));
            self.go(1);
            assert!(self.cd.hirq & CMOK != 0);
            let a = self.cd.answer;
            self.cd.read(0x24);
            a
        }
        fn data(&mut self, words: usize) -> Vec<u16> {
            let v = (0..words).map(|_| self.cd.read(0)).collect();
            assert_eq!(self.ask([0x0600, 0, 0, 0])[1], words as u16);
            v
        }
    }

    #[test]
    fn reads_a_file() {
        let big: Vec<u8> = (0..5000u32).map(|i| (i * 7) as u8).collect();
        let mut r = Rig::new(&[("FIRST.BIN", b"hello!"), ("BIG.DAT", &big)]);
        assert_eq!(r.cd.answer, [0x0043, 0x4442, 0x4C4F, 0x434B]);
        r.ask([0xE000, 0, 0, 0]);
        assert_eq!(r.ask([0xE100, 0, 0, 0])[1], 4);
        r.ask([0x7000, 0, 0x00FF, 0xFFFF]);
        assert_eq!(r.ask([0x7200, 0, 0, 0])[1..], [2, 0x100, 2]);
        r.ask([0x7300, 0, 0, 3]);
        let info = r.data(6);
        assert_eq!((info[1], info[3]), (150 + 21, 5000));
        // Into partition 5, by way of filter 5.
        r.ask([0x4800, 0, 0x500, 0]);
        r.ask([0x7400, 0, 0x500, 3]);
        r.go(200);
        assert!(r.cd.hirq & (EFLS | CSCT | PEND) == EFLS | CSCT | PEND, "{:X}", r.cd.hirq);
        assert_eq!(r.ask([0x5100, 0, 0x500, 0])[3], 3);
        assert_eq!(r.ask([0x5000, 0, 0, 0])[1..], [197, 24 << 8, 200]);
        r.ask([0x6300, 0, 0x500, 3]);
        let d = r.data(3072);
        assert!((0..2500).all(|i| d[i] == (big[i * 2] as u16) << 8 | big[i * 2 + 1] as u16));
        assert_eq!(r.ask([0x5100, 0, 0x500, 0])[3], 0);
        // There's nothing there now.
        assert_eq!(r.ask([0x6100, 0, 0x500, 1])[0] >> 8, 0x81);
    }

    #[test]
    fn filters_and_filling_up() {
        let mut r = Rig::new(&[("A", &vec![1; 300 * 2048])]);
        // One sector by its place, to partition 2; everything else to 3.
        r.ask([0x3000, 0, 0, 0]);
        r.ask([0x4000, 180, 0, 1]);
        r.ask([0x4440, 0, 0, 0]);
        r.ask([0x4603, 0x0201, 0, 0]);
        r.ask([0x4603, 0x03FF, 0x100, 0]);
        r.ask([0x1080, 170, 0x0080, 40]);
        r.go(600);
        assert_eq!((r.cd.partitions[2].len(), r.cd.partitions[3].len(), r.cd.partitions[2][0].fad), (1, 39, 180));
        assert_eq!(r.ask([0x0000, 0, 0, 0])[0] >> 8, PAUSE as u16);
        // At twice the speed there are 150 a second: and then it's full.
        r.ask([0x4804, 0, 0, 0]);
        r.ask([0x4840, 0, 0, 0]);
        r.ask([0x4440, 0, 0, 0]);
        r.ask([0x4603, 0x03FF, 0, 0]);
        r.ask([0x4400, 0, 0, 0]);
        r.ask([0x1080, 170, 0x0080, 290]);
        r.go(1000);
        let n = r.cd.partitions[3].len();
        assert!((130..152).contains(&n), "{n}");
        r.go(1000);
        assert_eq!((r.cd.partitions[3].len(), r.cd.hirq & BFUL), (200, BFUL));
        // Room again, and on it goes.
        r.ask([0x6200, 0, 0x300, 100]);
        r.go(1000);
        assert_eq!((r.cd.partitions[3].len(), r.cd.hirq & PEND), (190, PEND));
    }

    #[test]
    fn contents_and_where_it_is() {
        let mut r = Rig::new(&[("A", b"a")]);
        r.ask([0x0200, 0, 0, 0]);
        let t = r.data(204);
        assert_eq!((t[0], t[1], t[2], t[198], t[202], t[203]), (0x4100, 150, 0xFFFF, 0x4101, 0x4100, 150 + 21));
        let a = r.ask([0x0000, 0, 0, 0]);
        assert_eq!(a, [0x0180, 0x4101, 0x0100, 150]);
        // It says so again and again, if it's asked nothing.
        r.go(50);
        assert_eq!(r.cd.answer[0], 0x2180);
        r.cd.open();
        r.go(50);
        assert_eq!((r.cd.answer[0] >> 8, r.cd.hirq & DCHG), (0x26, DCHG));
    }
}
