//! An assembler for the SH-2, in the way GNU's is written: enough for
//! patching a program as it runs, and for writing whole ones (our BIOS is
//! made with it).
//!
//! A program goes in high work RAM at 0x06004000, where a disc's first file
//! would. What's in `.lwram` runs in low work RAM, and it's for the program
//! to copy it there: `__lwram_lma` is where it is, and `__lwram_start` and
//! `__lwram_end` where it goes. `mov.l =something,r0` puts the something in a
//! pool, which goes wherever the next `.pool` is.

use crate::sh2::isa::{Arg, rows};
use crate::expr::{self, Scope};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::Path;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Sort { Code, Data }

pub struct Line {
    /// Where it runs, and where it's kept.
    pub address: u32,
    pub kept: u32,
    pub bytes: Vec<u8>,
    pub sort: Sort,
    pub source: String,
    pub file: usize,
    pub line: u32,
}

#[derive(Default)]
pub struct Program {
    pub lines: Vec<Line>,
    /// Name, value, and whether it's somewhere rather than a number.
    pub labels: Vec<(String, u32, bool)>,
    pub files: Vec<String>,
    /// Where it goes.
    pub at: u32,
}

#[derive(Clone, Copy, PartialEq, Debug)]
struct Label {
    value: u32,
    place: bool,
}

/// What each part's called. The first four follow one another; the last two are somewhere else, though `.lwram` is kept with the rest.
const SECTIONS: [&str; 6] = ["text", "rodata", "data", "bss", "lwram", "lbss"];
const COUNT: usize = SECTIONS.len();
const EMPTY: [bool; COUNT] = [false, false, false, true, false, true];
const LOW: u32 = 0x0020_0000;
/// Where a program without a disc goes, and starts.
pub const PROGRAM: u32 = 0x0600_4000;

#[derive(Clone, Copy, PartialEq, Default, Debug)]
struct Place {
    run: u32,
    kept: u32,
}

struct Names<'a> {
    p: &'a Pass<'a>,
    at: u32,
    index: Option<u32>,
    /// The first name asked for, and one that isn't there.
    first: RefCell<Option<Label>>,
    missing: Cell<bool>,
}
impl Scope for Names<'_> {
    fn name(&self, n: &str) -> Option<i64> {
        if let (Some(i), "i") = (self.index, n) {
            return Some(i as i64);
        }
        if n == "." || n == "pc" && self.p.patch {
            return Some(self.at as i64);
        }
        let l = self.p.find(n);
        if let Some(l) = l {
            self.first.borrow_mut().get_or_insert(l);
            return Some(l.value as i64);
        }
        if let Some(v) = self.p.outside.name(n).filter(|_| n.len() > 2 || self.p.patch) {
            return Some(v);
        }
        if let Some(v) = crate::names::address(n) {
            return Some(v as i64);
        }
        self.missing.set(true);
        self.p.lenient.then_some(self.at as i64)
    }
    fn read(&self, a: u32, n: u32) -> u32 {
        self.p.outside.read(a, n)
    }
    fn bare(&self) -> bool {
        self.p.patch
    }
}

struct Macro {
    args: Vec<(String, String)>,
    /// The last one's everything that's left.
    rest: bool,
    lines: Vec<Source>,
}

struct Pass<'a> {
    labels: HashMap<String, Label>,
    order: Vec<String>,
    outside: &'a dyn Scope,
    patch: bool,
    /// The first time through, names that aren't known yet are let by.
    lenient: bool,
    /// Where each part is, from last time, and how far through each it's got.
    bases: [Place; COUNT],
    used: [u32; COUNT],
    section: usize,
    back: Vec<usize>,
    /// Which names have been given out as numbers: `1:`, for `1b` and `1f`.
    numbered: HashMap<u32, u32>,
    macros: HashMap<String, Macro>,
    calls: u32,
    aliases: HashMap<String, usize>,
    /// Words waiting for somewhere to go, for each part; and where the last ones went.
    pool: [Vec<Word>; COUNT],
    pools: [u32; COUNT],
    pooled: HashMap<(usize, u32, usize), u32>,
    pooled_now: HashMap<(usize, u32, usize), u32>,
    rows: Vec<(u32, Vec<u8>)>,
    out: Vec<Line>,
    last: Sort,
    /// Which of a table's being worked out.
    index: Option<u32>,
    file: usize,
    line: u32,
    text: String,
    depth: u32,
}
#[derive(Clone, PartialEq)]
struct Word {
    value: u32,
    /// (One that isn't known is never the same as another.)
    known: bool,
}

/// Splits at commas that aren't inside anything.
pub fn split(s: &str) -> Vec<&str> {
    let (mut out, mut depth, mut quote, mut from) = (vec![], 0, None, 0);
    let mut last = ' ';
    for (i, c) in s.char_indices() {
        match (quote, c) {
            (Some(q), c) if c == q && last != '\\' => quote = None,
            (Some(_), _) => {}
            (None, '"') => quote = Some(c),
            // (A quote in front of a comma's a character's.)
            (None, '\'') if s[i + 1..].chars().nth(1) == Some('\'') => quote = Some(c),
            (None, '(' | '[' | '{') => depth += 1,
            (None, ')' | ']' | '}') => depth -= 1,
            (None, ',') if depth == 0 => {
                out.push(s[from..i].trim());
                from = i + 1;
            }
            _ => {}
        }
        last = if last == '\\' { ' ' } else { c };
    }
    if !s[from..].trim().is_empty() || !out.is_empty() {
        out.push(s[from..].trim());
    }
    out
}

/// Takes a line's comments out, and splits it at semicolons. `open` is whether it's inside one that goes on over lines.
fn statements(l: &str, open: &mut bool) -> Vec<String> {
    let mut out = vec![String::new()];
    let c: Vec<char> = l.chars().collect();
    let mut quote = false;
    let mut i = 0;
    if !*open && l.trim_start().starts_with('#') {
        return vec![];
    }
    while i < c.len() {
        let two = (c[i], c.get(i + 1).copied().unwrap_or(' '));
        if *open {
            if two == ('*', '/') { *open = false; i += 1 }
        } else if quote {
            out.last_mut().unwrap().push(c[i]);
            if c[i] == '\\' && i + 1 < c.len() {
                i += 1;
                out.last_mut().unwrap().push(c[i]);
            } else if c[i] == '"' {
                quote = false;
            }
        } else if c[i] == '\'' && c.get(i + 2) == Some(&'\'') {
            out.last_mut().unwrap().extend(&c[i..i + 3]);
            i += 2;
        } else if two == ('/', '*') {
            *open = true;
            i += 1;
            out.last_mut().unwrap().push(' ');
        } else if c[i] == '!' && two.1 != '=' || two == ('/', '/') {
            break;
        } else if c[i] == ';' {
            out.push(String::new());
        } else {
            quote = c[i] == '"';
            out.last_mut().unwrap().push(c[i]);
        }
        i += 1;
    }
    // (Names go on their own, so what's after them can be anything.)
    let mut apart = vec![];
    for s in out {
        let mut rest = s.trim();
        while let Some((n, r)) = rest.split_once(':').filter(|(n, _)| !n.is_empty() && n.chars().all(|c| c.is_ascii_alphanumeric() || "_.$\\@()".contains(c))) {
            apart.push(format!("{n}:"));
            rest = r.trim();
        }
        if !rest.is_empty() {
            apart.push(rest.into());
        }
    }
    apart
}

fn string(s: &str) -> Result<Vec<u8>, String> {
    let s = s.trim();
    let s = s.strip_prefix('"').and_then(|s| s.strip_suffix('"')).ok_or("It needs some text, in quotes.")?;
    let mut out = vec![];
    let mut c = s.bytes().peekable();
    while let Some(b) = c.next() {
        if b != b'\\' {
            out.push(b);
            continue;
        }
        match c.next() {
            Some(b'n') => out.push(10),
            Some(b't') => out.push(9),
            Some(b'r') => out.push(13),
            Some(d @ b'0'..=b'7') => {
                let mut v = (d - b'0') as u32;
                for _ in 0..2 {
                    if let Some(d @ b'0'..=b'7') = c.peek().copied() { v = v * 8 + (d - b'0') as u32; c.next(); }
                }
                out.push(v as u8);
            }
            Some(b'x') => {
                let mut v = 0;
                while let Some(d) = c.peek().and_then(|d| (*d as char).to_digit(16)) { v = v * 16 + d; c.next(); }
                out.push(v as u8);
            }
            Some(b) => out.push(b),
            None => {}
        }
    }
    Ok(out)
}

impl<'a> Pass<'a> {
    fn find(&self, n: &str) -> Option<Label> {
        let b = n.as_bytes();
        let last = *b.last()?;
        if (last == b'b' || last == b'f') && b.len() > 1 && b[..b.len() - 1].iter().all(u8::is_ascii_digit) {
            let k: u32 = n[..n.len() - 1].parse().ok()?;
            let so_far = self.numbered.get(&k).copied().unwrap_or(0);
            return self.labels.get(&format!("{k}@{}", if last == b'f' { so_far + 1 } else { so_far })).copied();
        }
        self.labels.get(n).copied()
    }
    fn at(&self) -> u32 {
        self.bases[self.section].run.wrapping_add(self.used[self.section])
    }
    /// An expression, what name it starts with, and whether everything in it's known.
    fn work_out(&self, e: &str) -> Result<(i64, Option<Label>, bool), String> {
        let e = e.trim();
        let n = Names { p: self, at: self.at(), index: self.index, first: RefCell::new(None), missing: Cell::new(false) };
        let v = expr::eval(e, &n)?;
        Ok((v, n.first.take(), !n.missing.get()))
    }
    fn eval(&self, e: &str) -> Result<i64, String> {
        // (Sums come out as 32 bits, whatever their sign.)
        self.work_out(e).map(|v| if v.0 > i32::MAX as i64 { v.0 as u32 as i32 as i64 } else { v.0 })
    }
    fn word(&self, e: &str) -> Result<(u32, bool), String> {
        let (v, _, known) = self.work_out(e)?;
        Ok((v as u32, known))
    }
    fn fits(&self, v: i64, bytes: u32) -> Result<(), String> {
        let top = 1i64 << (8 * bytes);
        if self.lenient || (-(top / 2)..top).contains(&v) { Ok(()) } else { Err(format!("{v} doesn’t fit in {bytes} byte{}.", if bytes == 1 { "" } else { "s" })) }
    }

    fn label(&mut self, n: &str, l: Label, again: bool) -> Result<(), String> {
        let number = n.contains('@');
        if !number && (!n.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_' || c == '.') || !n.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.' || c == '$')) {
            return Err(format!("“{n}” won’t do as a name."));
        }
        if self.order.iter().any(|o| o == n) {
            if !again {
                return Err(format!("“{n}” is there twice."));
            }
        } else {
            self.order.push(n.into());
        }
        self.labels.insert(n.into(), l);
        Ok(())
    }

    fn emit(&mut self, bytes: Vec<u8>, sort: Sort) -> Result<(), String> {
        if bytes.is_empty() {
            return Ok(());
        }
        let s = self.section;
        if EMPTY[s] && bytes.iter().any(|b| *b != 0) {
            return Err(format!("Nothing in “.{}” is kept: it can only be “.space”.", SECTIONS[s]));
        }
        let (address, kept) = (self.at(), self.bases[s].kept.wrapping_add(self.used[s]));
        self.used[s] += bytes.len() as u32;
        if self.used[s] > 32 << 20 {
            return Err("That’s more than there’s room for.".into());
        }
        self.last = sort;
        if !EMPTY[s] {
            self.out.push(Line { address, kept, bytes, sort, source: self.text.clone(), file: self.file, line: self.line });
        }
        Ok(())
    }

    // MARK: Lines

    fn run(&mut self, lines: &[Source]) -> Result<(), (usize, u32, String)> {
        let mut i = 0;
        // Which .ifs it's in: whether this part's wanted, and whether one has been.
        let mut ifs: Vec<(bool, bool)> = vec![];
        while i < lines.len() {
            let l = &lines[i];
            i += 1;
            if self.depth <= 1 {
                (self.file, self.line) = (l.file, l.line);
            }
            let here = (self.file, self.line);
            let fail = |e: String| (here.0, here.1, e);
            let t = l.text.trim();
            let (word, rest) = t.split_once(char::is_whitespace).map_or((t, ""), |(a, b)| (a, b.trim()));
            let w = word.to_lowercase();
            let on = ifs.iter().all(|x| x.0);
            if w.starts_with(".if") {
                let v = on && match w.as_str() {
                    ".ifdef" => self.labels.contains_key(rest) && self.order.iter().any(|o| o == rest) || self.outside.name(rest).is_some(),
                    ".ifndef" | ".ifnotdef" => !self.order.iter().any(|o| o == rest),
                    ".ifb" => rest.is_empty(),
                    ".ifnb" => !rest.is_empty(),
                    ".ifc" | ".ifnc" => { let a = split(rest); (a.first() == a.get(1)) == (w == ".ifc") }
                    _ => {
                        let v = self.eval(rest).map_err(fail)?;
                        match w.as_str() { ".if" | ".ifne" => v != 0, ".ifeq" => v == 0, ".ifgt" => v > 0, ".ifge" => v >= 0, ".iflt" => v < 0, ".ifle" => v <= 0, _ => return Err(fail(format!("There’s no “{w}”."))) }
                    }
                };
                ifs.push((v, v || !on));
                continue;
            }
            match w.as_str() {
                ".else" => {
                    let x = ifs.last_mut().ok_or_else(|| fail("There’s no “.if” for it.".into()))?;
                    *x = (!x.1, true);
                    continue;
                }
                ".elseif" => {
                    let done = ifs.last().ok_or_else(|| fail("There’s no “.if” for it.".into()))?.1;
                    let v = !done && self.eval(rest).map_err(fail)? != 0;
                    *ifs.last_mut().unwrap() = (v, done || v);
                    continue;
                }
                ".endif" => {
                    ifs.pop().ok_or_else(|| fail("There’s no “.if” for it.".into()))?;
                    continue;
                }
                _ if !on => continue,
                ".macro" | ".rept" | ".irp" | ".irpc" => {
                    // Everything to the end of it, with whatever's inside it.
                    let from = i;
                    let mut deep = 1;
                    let (open, close): (&[&str], &str) = if w == ".macro" { (&[".macro"], ".endm") } else { (&[".rept", ".irp", ".irpc"], ".endr") };
                    while deep > 0 {
                        let l = lines.get(i).ok_or_else(|| fail(format!("There’s no “{close}” for it.")))?;
                        let x = l.text.split_whitespace().next().unwrap_or("").to_lowercase();
                        deep += open.contains(&x.as_str()) as i32 - (x == close) as i32;
                        i += 1;
                    }
                    let inside = &lines[from..i - 1];
                    self.repeat(&w, rest, inside).map_err(|(f, l, e)| if f == usize::MAX { fail(e) } else { (f, l, e) })?;
                    continue;
                }
                ".exitm" => return Ok(()),
                _ => {}
            }
            if let Some(d) = &l.data {
                self.text = l.text.clone();
                self.emit(d.to_vec(), Sort::Data).map_err(fail)?;
                continue;
            }
            self.one(t).map_err(|e| e.unwrap_or_else(&fail))?;
        }
        if !ifs.is_empty() {
            return Err((self.file, self.line, "There’s an “.if” without its “.endif”.".into()));
        }
        Ok(())
    }

    fn repeat(&mut self, w: &str, rest: &str, inside: &[Source]) -> Result<(), (usize, u32, String)> {
        let fail = |e: String| (usize::MAX, 0, e);
        if w == ".macro" {
            let (name, args) = rest.split_once([' ', '\t', ',']).unwrap_or((rest, ""));
            // (They can be apart by commas, or only by spaces.)
            let args = if args.contains(',') { split(args) } else { args.split_whitespace().collect() };
            let rest = args.last().is_some_and(|a| a.ends_with(":vararg"));
            let args = args.iter().map(|a| { let (n, v) = a.split_once('=').unwrap_or((a, "")); (n.split(':').next().unwrap().trim().to_string(), v.trim().to_string()) }).collect();
            self.macros.insert(name.to_lowercase(), Macro { args, rest, lines: inside.to_vec() });
            return Ok(());
        }
        let mut all: Vec<Source> = vec![];
        if w == ".rept" {
            let n = self.eval(rest).map_err(fail)?;
            if !(0..=65_536).contains(&n) {
                return Err(fail("That’s too many times.".into()));
            }
            (0..n).for_each(|_| all.extend_from_slice(inside));
        } else {
            let (name, list) = rest.split_once([',', ' ']).ok_or_else(|| fail("It needs a name, and what to go through.".into()))?;
            let values: Vec<String> = if w == ".irpc" { list.trim().chars().map(String::from).collect() } else { split(list).iter().map(|s| s.to_string()).collect() };
            for v in values {
                all.extend(inside.iter().map(|l| Source { text: fill(&l.text, &[(name.trim().to_string(), v.clone())], 0), ..l.clone() }));
            }
        }
        self.inside(&all)
    }
    fn inside(&mut self, lines: &[Source]) -> Result<(), (usize, u32, String)> {
        self.depth += 1;
        if self.depth > 40 {
            return Err((self.file, self.line, "It goes round in circles: a macro uses itself.".into()));
        }
        // (In a loop each line's its own; in a macro they're all where it was used.)
        let r = self.run(lines);
        self.depth -= 1;
        r
    }

    /// A statement, perhaps with labels before it. (`Err(Some)` says where, if it's somewhere else.)
    fn one(&mut self, t: &str) -> Result<(), OneError> {
        let mut rest = t;
        let w = rest.split(char::is_whitespace).next().unwrap_or("").to_lowercase();
        if !w.starts_with(".gfx") && !self.rows.is_empty() {
            let b = self.characters()?;
            self.emit(b, Sort::Data)?;
        }
        loop {
            // A name: with a colon, or a sign to say what it is.
            let word = rest.split([' ', '\t', ':', '=']).next().unwrap_or("");
            let after = rest[word.len()..].trim_start();
            if !word.is_empty() && after.starts_with(':') {
                let place = Label { value: self.at(), place: true };
                if let Ok(k) = word.parse::<u32>() {
                    let n = self.numbered.entry(k).or_insert(0);
                    *n += 1;
                    let key = format!("{k}@{n}");
                    self.label(&key, place, false)?;
                } else {
                    self.label(word, place, false)?;
                }
                rest = after[1..].trim();
                if rest.is_empty() {
                    return Ok(());
                }
                continue;
            }
            if !word.is_empty() && after.starts_with('=') && !after.starts_with("==") && !matches!(word.to_lowercase().as_str(), "mov" | "mov.l") {
                let (v, l, _) = self.work_out(&after[1..])?;
                self.label(word, Label { value: v as u32, place: l.is_some_and(|l| l.place) }, true)?;
                return Ok(());
            }
            break;
        }
        self.text = rest.into();
        let (word, args) = rest.split_once(char::is_whitespace).map_or((rest, ""), |(a, b)| (a, b.trim()));
        let w = word.to_lowercase();
        if let Some(m) = self.macros.get(&w) {
            let given = if args.contains(',') || args.contains('"') { split(args) } else { args.split_whitespace().collect() };
            // By name, or in order.
            let mut values = m.args.clone();
            let mut next = 0;
            for g in given {
                if let Some((n, v)) = g.split_once('=').filter(|(n, _)| m.args.iter().any(|a| a.0 == n.trim())) {
                    values.iter_mut().find(|a| a.0 == n.trim()).unwrap().1 = v.trim().into();
                    continue;
                }
                if m.rest && next >= values.len() {
                    let v = &mut values.last_mut().unwrap().1;
                    *v = format!("{v}, {g}");
                    continue;
                }
                let Some(v) = values.get_mut(next) else { return Err(format!("“{word}” has only {} thing{} after it.", m.args.len(), if m.args.len() == 1 { "" } else { "s" }).into()) };
                v.1 = g.into();
                next += 1;
            }
            self.calls += 1;
            let lines: Vec<Source> = m.lines.iter().map(|l| Source { text: fill(&l.text, &values, self.calls), ..l.clone() }).collect();
            // (Everything it makes is this line's.)
            let was = self.depth;
            self.depth = self.depth.max(1);
            let r = self.inside(&lines);
            self.depth = was;
            return r.map_err(|e| OneError::At(e.0, e.1, format!("In “{word}”: {}", e.2)));
        }
        if w.starts_with('.') {
            return self.directive(&w, args).map_err(Into::into);
        }
        if self.at() & 1 != 0 {
            return Err("It isn’t on a boundary: it needs “.align 1” before it.".to_string().into());
        }
        let b = self.code(&w, args)?.map_or(vec![], |v| v.to_be_bytes().to_vec());
        self.emit(b, Sort::Code)?;
        Ok(())
    }

    /// The words that are waiting, here.
    fn flush(&mut self) -> Result<(), String> {
        let s = self.section;
        let words = std::mem::take(&mut self.pool[s]);
        let p = self.pools[s];
        self.pools[s] += 1;
        if words.is_empty() {
            return Ok(());
        }
        self.align(4)?;
        self.text = String::new();
        let line = std::mem::take(&mut self.line);
        for (i, w) in words.iter().enumerate() {
            self.pooled_now.insert((s, p, i), self.at());
            self.emit(w.value.to_be_bytes().to_vec(), Sort::Data)?;
        }
        self.line = line;
        Ok(())
    }
    /// Somewhere a word will be: where it went last time.
    fn from_pool(&mut self, value: u32, known: bool) -> u32 {
        let s = self.section;
        let w = Word { value, known };
        let i = self.pool[s].iter().position(|x| known && *x == w).unwrap_or_else(|| {
            self.pool[s].push(w);
            self.pool[s].len() - 1
        });
        self.pooled.get(&(s, self.pools[s], i)).copied().unwrap_or(self.at() + 4 & !3)
    }
    fn align(&mut self, n: u32) -> Result<(), String> {
        let mut by = (n - self.at() % n) % n;
        let sort = self.last;
        let mut b = vec![];
        // (Between instructions it does nothing at all; anywhere else it's empty.)
        if sort != Sort::Data && self.out.last().is_some_and(|l| l.address + l.bytes.len() as u32 == self.at()) {
            while by >= 2 && by % 2 == 0 {
                b.extend([0, 9]);
                by -= 2;
            }
        }
        b.resize(b.len() + by as usize, 0);
        let sort = if by > 0 { Sort::Data } else { sort };
        self.emit(b, sort)
    }

    // MARK: Directives

    fn directive(&mut self, w: &str, rest: &str) -> Result<(), String> {
        let args = split(rest);
        let mut data = vec![];
        match w {
            ".global" | ".globl" | ".extern" | ".local" | ".hidden" | ".size" | ".type" | ".file" | ".loc" | ".ident" | ".end" | ".title" | ".list" | ".nolist" | ".big" => {}
            ".little" => return Err("A Saturn’s big-endian.".into()),
            ".section" => {
                let n = args.first().copied().unwrap_or("").trim_matches('"').trim_start_matches('.').to_lowercase();
                let n = n.split('.').next().unwrap();
                self.section = SECTIONS.iter().position(|s| *s == n).ok_or_else(|| format!("There’s no section called “{}”: there’s .text, .rodata, .data, .bss, .lwram and .lbss.", args.first().unwrap_or(&"")))?;
            }
            ".text" | ".rodata" | ".data" | ".bss" | ".lwram" | ".lbss" => self.section = SECTIONS.iter().position(|s| *s == &w[1..]).unwrap(),
            ".pushsection" => {
                self.back.push(self.section);
                return self.directive(".section", rest);
            }
            ".popsection" => self.section = self.back.pop().ok_or("There’s nothing to go back to.")?,
            ".org" => {
                let v = self.eval(args.first().ok_or("Where?")?)? as u32;
                // (A small number's from the start of this part.)
                let v = if v < 0x0010_0000 && self.bases[self.section].run >= 0x0010_0000 { v } else { v.wrapping_sub(self.bases[self.section].run) };
                let by = v.wrapping_sub(self.used[self.section]);
                if by > 32 << 20 {
                    return if self.lenient { Ok(()) } else { Err("It can’t go back.".into()) };
                }
                let fill = args.get(1).map_or(Ok(0), |a| self.eval(a))? as u8;
                data = vec![fill; by as usize];
            }
            ".equ" | ".set" | ".equiv" => {
                let [n, v] = args[..] else { return Err("It needs a name, and what it is.".into()) };
                let (v, l, _) = self.work_out(v)?;
                return self.label(n, Label { value: v as u32, place: l.is_some_and(|l| l.place) }, w != ".equiv");
            }
            ".req" | ".unreq" => return Err("It’s “name .req register”.".into()),
            ".byte" => for a in &args {
                if a.starts_with('"') {
                    data.extend(string(a)?);
                    continue;
                }
                let v = self.eval(a)?;
                self.fits(v, 1)?;
                data.push(v as u8);
            },
            ".word" | ".hword" | ".short" | ".2byte" | ".half" | ".uaword" => for a in &args {
                let v = self.eval(a)?;
                self.fits(v, 2)?;
                data.extend((v as u16).to_be_bytes());
            },
            ".long" | ".int" | ".4byte" | ".ualong" => for a in &args { data.extend(self.word(a)?.0.to_be_bytes()) },
            ".quad" | ".8byte" => for a in &args { data.extend(self.eval(a)?.to_be_bytes()) },
            ".ascii" => for a in &args { data.extend(string(a)?) },
            ".asciz" | ".string" => for a in &args { data.extend(string(a)?); data.push(0) },
            ".space" | ".skip" | ".zero" | ".fill" => {
                let n = self.eval(args.first().ok_or("How many?")?)?;
                let rest: Vec<i64> = args[1..].iter().map(|a| self.eval(a)).collect::<Result<_, _>>()?;
                // (.fill has how big each is in the middle.)
                let (size, v) = if w == ".fill" { (rest.first().copied().unwrap_or(1).clamp(0, 8), rest.get(1).copied().unwrap_or(0)) } else { (1, rest.first().copied().unwrap_or(0)) };
                if !(0..=32 << 20).contains(&(n * size)) {
                    return if self.lenient { Ok(()) } else { Err("That’s too many.".into()) };
                }
                (0..n).for_each(|_| data.extend(&v.to_be_bytes()[8 - size as usize..]));
            }
            ".align" | ".p2align" | ".balign" | ".even" => {
                let n = match args.first() { Some(a) => self.eval(a)?, None => if w == ".even" { 1 } else { 2 } };
                let n = if w == ".balign" { n.max(1) as u32 } else { 1 << n.clamp(0, 16) };
                return if args.len() > 1 && !args[1].is_empty() {
                    let v = self.eval(args[1])? as u8;
                    let by = (n - self.at() % n) % n;
                    self.emit(vec![v; by as usize], Sort::Data)
                } else {
                    self.align(n)
                };
            }
            ".ltorg" | ".pool" => return self.flush(),
            ".error" | ".err" => return Err(string(rest).map_or("It says there’s something wrong.".into(), |s| String::from_utf8_lossy(&s).into_owned())),
            ".warning" | ".print" => {}
            ".rgb" => for a in &args {
                let v = self.eval(a)?;
                data.extend(((0x8000 | (v >> 19 & 31) | (v >> 11 & 31) << 5 | (v >> 3 & 31) << 10) as u16).to_be_bytes());
            },
            // .sine COUNT, SIZE [, MIDDLE]: once round, as words; or as bytes, or longs.
            ".sine" | ".sineb" | ".sinel" => {
                if args.len() < 2 {
                    return Err("It needs how many, and how big.".into());
                }
                let (n, size) = (self.eval(args[0])?.clamp(1, 4096), self.eval(args[1])? as f64);
                let middle = args.get(2).map_or(Ok(0), |a| self.eval(a))?;
                for i in 0..n {
                    let v = (((i as f64 / n as f64) * std::f64::consts::TAU).sin() * size).round() as i64 + middle;
                    data.extend(&v.to_be_bytes()[match w { ".sineb" => 7, ".sinel" => 4, _ => 6 }..]);
                }
            }
            // .tabw COUNT, SOMETHING: that many, of an expression with `i` in it.
            ".tabb" | ".tabw" | ".tabl" => {
                if args.len() != 2 {
                    return Err("It needs how many, and what, with “i” in it.".into());
                }
                let n = self.eval(args[0])?.clamp(0, 65_536) as u32;
                for i in 0..n {
                    self.index = Some(i);
                    let v = self.eval(args[1]);
                    self.index = None;
                    data.extend(&v?.to_be_bytes()[match w { ".tabb" => 7, ".tabw" => 6, _ => 4 }..]);
                }
            }
            // Rows of pixels, a digit each: .gfx for cells, which are collected until there's something else, and .pix for sprites, straight across.
            ".gfx1" | ".gfx4" | ".gfx8" | ".pix4" | ".pix8" => {
                let row: Vec<u8> = rest.trim_matches('"').chars().map(|c| if c == '.' { Some(0) } else { c.to_digit(36).map(|d| d as u8) }).collect::<Option<_>>().ok_or("Pixels are digits, letters after 9, or dots.")?;
                if row.is_empty() || row.len() % 8 != 0 {
                    return Err("A row’s eight pixels, or a multiple of it.".into());
                }
                match w {
                    ".pix4" => data.extend(row.chunks(2).map(|p| p[0] << 4 | p[1] & 15)),
                    ".pix8" => data.extend(row),
                    _ => {
                        self.rows.push((w[4..].parse().unwrap(), row));
                        return Ok(());
                    }
                }
            }
            _ if args.first().is_some() && w == ".incbin" => {}
            _ => return Err(format!("There’s no “{w}”.")),
        }
        self.emit(data, Sort::Data)
    }

    /// The rows so far, as tiles.
    fn characters(&mut self) -> Result<Vec<u8>, String> {
        let rows = std::mem::take(&mut self.rows);
        let Some((deep, first)) = rows.first() else { return Ok(vec![]) };
        let wide = first.len();
        if rows.len() % 8 != 0 || rows.iter().any(|r| r.1.len() != wide || r.0 != *deep) {
            return Err("The rows of pixels before this aren’t in eights, or aren’t all as long.".into());
        }
        let mut out = vec![];
        for block in rows.chunks(8) {
            for t in 0..wide / 8 {
                for r in block {
                    let r = &r.1[t * 8..t * 8 + 8];
                    match deep {
                        1 => out.push(r.iter().enumerate().fold(0, |v, (i, c)| v | (*c != 0) as u8 * (0x80 >> i))),
                        4 => out.extend(r.chunks(2).map(|p| p[0] << 4 | p[1] & 15)),
                        _ => out.extend(r),
                    }
                }
            }
        }
        Ok(out)
    }

    // MARK: Operands

    fn register(&self, s: &str) -> Option<u32> {
        let l = s.trim().to_lowercase();
        if let Some(r) = self.aliases.get(&l) {
            return Some(*r as u32);
        }
        if l == "sp" {
            return Some(15);
        }
        let n = l.strip_prefix('r')?;
        n.parse::<u32>().ok().filter(|v| *v < 16 && !n.starts_with('+') && (n.len() == 1 || !n.starts_with('0')))
    }
    fn need(&self, s: Option<&&str>) -> Result<u32, String> {
        let s = s.ok_or("There’s a register missing.")?;
        self.register(s).ok_or_else(|| format!("“{s}” isn’t a register."))
    }
    fn number(&self, s: &str) -> Result<i64, String> {
        self.eval(s.trim().trim_start_matches('#'))
    }
    // MARK: Instructions

    fn code(&mut self, w: &str, rest: &str) -> Result<Option<u16>, String> {
        // name .req register
        if let Some(r) = rest.to_lowercase().strip_prefix(".req") {
            let r = self.need(Some(&r.trim()))?;
            self.aliases.insert(w.into(), r as usize);
            return Ok(None);
        }
        let a = split(rest);
        // mov.l =value,rn: from a pool, unless it'll go in the instruction itself.
        if let Some(v) = a.first().and_then(|a| a.strip_prefix('=')) {
            if w != "mov.l" && w != "mov" || a.len() != 2 {
                return Err("Only “mov.l =something,rn” can do that.".into());
            }
            let n = self.need(a.get(1))?;
            let (v, known) = self.word(v)?;
            if known && v as i8 as i32 as u32 == v {
                return Ok(Some((0xE000 | n << 8 | v & 255) as u16));
            }
            let p = self.from_pool(v, known);
            return self.ahead(p, 4).map(|d| Some((0xD000 | n << 8 | d) as u16)).map_err(|_| "Its number’s too far away: it needs a “.pool” nearer.".into());
        }
        let mut why = None;
        let mut known = false;
        for r in rows().iter().filter(|r| r.name == w) {
            known = true;
            if r.args.len() != a.len() {
                continue;
            }
            let mut word = r.word as u32;
            let all = r.args.iter().zip(&a).try_for_each(|(k, s)| self.fit(*k, s).map(|v| word |= v));
            match all {
                Ok(()) => return Ok(Some(word as u16)),
                // (The most telling reason: one that isn't only that it's written another way.)
                Err(Some(e)) => why = Some(e),
                Err(None) => {}
            }
        }
        Err(why.unwrap_or_else(|| if known { format!("“{w}” can’t be used like that.") } else { format!("There’s no “{w}” instruction.") }))
    }

    /// How far ahead somewhere is, in twos or fours.
    fn ahead(&self, to: u32, by: u32) -> Result<u32, String> {
        let off = to.wrapping_sub((self.at() + 4) & !(by - 1));
        if self.lenient {
            return Ok(0);
        }
        if off > 255 * by || off % by != 0 { Err(format!("It’s too far away, or isn’t on a boundary: it can be {} bytes ahead at most.", 255 * by)) } else { Ok(off / by) }
    }

    /// Something after an instruction's name, as bits: or why not, or nothing if it isn't that sort of thing at all.
    fn fit(&self, k: Arg, s: &str) -> Result<u32, Option<String>> {
        let none = None::<String>;
        let l = s.to_lowercase().replace([' ', '\t'], "");
        let reg = |s: &str| self.register(s).ok_or(none.clone());
        // What's in brackets, as its two halves.
        let pair = || -> Result<(String, String), Option<String>> {
            let i = s.trim().strip_prefix('@').and_then(|s| s.trim().strip_prefix('(')).and_then(|s| s.strip_suffix(')')).ok_or(none.clone())?;
            let v = split(i);
            if v.len() == 2 { Ok((v[0].into(), v[1].to_lowercase())) } else { Err(None) }
        };
        let within = |v: i64, low: i64, high: i64| if self.lenient || (low..=high).contains(&v) { Ok(v as u32) } else { Err(Some(format!("{v} won’t go: it’s from {low} to {high}."))) };
        let disp = |d: &str, by: u32, most: u32| -> Result<u32, Option<String>> {
            let v = self.number(d).map_err(Some)?;
            if !self.lenient && v % by as i64 != 0 {
                return Err(Some(format!("{v} isn’t a multiple of {by}.")));
            }
            Ok(within(v, 0, (most * by) as i64)? / by & most)
        };
        match k {
            Arg::N => reg(s).map(|r| r << 8),
            Arg::M => reg(s).map(|r| r << 4),
            Arg::Named(n) => if l == n.to_lowercase() || n == "R0" && self.register(s) == Some(0) { Ok(0) } else { Err(None) },
            Arg::Imm | Arg::Bits => {
                if self.register(s).is_some() || !s.starts_with('#') {
                    return Err(None);
                }
                let v = self.number(s).map_err(Some)?;
                Ok(if k == Arg::Imm { within(v, -128, 127) } else { within(v, 0, 255) }? & 255)
            }
            Arg::AtN | Arg::AtM | Arg::BeforeN | Arg::AfterN | Arg::AfterM => {
                let i = l.strip_prefix('@').ok_or(none.clone())?;
                let i = match k {
                    Arg::BeforeN => i.strip_prefix('-').ok_or(none.clone())?,
                    Arg::AfterN | Arg::AfterM => i.strip_suffix('+').ok_or(none.clone())?,
                    _ => i,
                };
                Ok(reg(i)? << if matches!(k, Arg::AtM | Arg::AfterM) { 4 } else { 8 })
            }
            Arg::DispN(by) | Arg::DispM(by) => {
                let (d, r) = pair()?;
                if self.register(&d).is_some() {
                    return Err(None);
                }
                Ok(reg(&r)? << if matches!(k, Arg::DispN(_)) { 8 } else { 4 } | disp(&d, by, 15)?)
            }
            Arg::R0N | Arg::R0M => {
                let (d, r) = pair()?;
                if self.register(&d) != Some(0) {
                    return Err(None);
                }
                Ok(reg(&r)? << if k == Arg::R0N { 8 } else { 4 })
            }
            Arg::Gbr(by) => {
                let (d, r) = pair()?;
                if r != "gbr" || self.register(&d).is_some() { Err(None) } else { disp(&d, by, 255) }
            }
            Arg::R0Gbr => {
                let (d, r) = pair()?;
                if r != "gbr" || self.register(&d) != Some(0) { Err(None) } else { Ok(0) }
            }
            Arg::Ahead(by) => {
                if let Ok((d, r)) = pair() {
                    return if r == "pc" { disp(&d, by, 255) } else { Err(None) };
                }
                if s.starts_with(['@', '#']) || self.register(s).is_some() {
                    return Err(None);
                }
                self.ahead(self.eval(s).map_err(Some)? as u32, by).map_err(Some)
            }
            Arg::Near | Arg::Far => {
                let off = (self.eval(s).map_err(Some)? as u32).wrapping_sub(self.at() + 4) as i32;
                let (most, bits) = if k == Arg::Near { (256, 0xFF) } else { (4096, 0xFFF) };
                if !self.lenient && (off & 1 != 0 || !(-most..most).contains(&off)) {
                    return Err(Some(format!("It’s too far to branch: {off} bytes, and it’s {most} at most.")));
                }
                Ok(off as u32 >> 1 & bits)
            }
        }
    }
}

enum OneError {
    Here(String),
    At(usize, u32, String),
}
impl From<String> for OneError {
    fn from(e: String) -> Self {
        OneError::Here(e)
    }
}
impl OneError {
    fn unwrap_or_else(self, f: impl Fn(String) -> (usize, u32, String)) -> (usize, u32, String) {
        match self { OneError::Here(e) => f(e), OneError::At(a, b, c) => (a, b, c) }
    }
}

/// Puts a macro's values in: `\name`, `\()` for nothing, and `\@` for a number that's different each time.
fn fill(t: &str, values: &[(String, String)], call: u32) -> String {
    let mut out = String::new();
    let mut rest = t;
    while let Some(i) = rest.find('\\') {
        out += &rest[..i];
        rest = &rest[i + 1..];
        if let Some(r) = rest.strip_prefix("()") {
            rest = r;
        } else if let Some(r) = rest.strip_prefix('@') {
            out += &call.to_string();
            rest = r;
        } else {
            let n = rest.find(|c: char| !c.is_ascii_alphanumeric() && c != '_').unwrap_or(rest.len());
            match values.iter().find(|v| v.0 == rest[..n]) {
                Some(v) => {
                    out += &v.1;
                    rest = &rest[n..];
                }
                None => out.push('\\'),
            }
        }
    }
    out + rest
}

/// A statement of source, and where it's from.
#[derive(Clone)]
struct Source {
    file: usize,
    line: u32,
    text: String,
    /// What `.incbin` had it bring in.
    data: Option<std::sync::Arc<Vec<u8>>>,
}
impl Source {
    fn all(text: &str, file: usize) -> Vec<Source> {
        let mut open = false;
        text.lines().enumerate().flat_map(|(i, l)| statements(l, &mut open).into_iter().map(move |text| Source { file, line: i as u32 + 1, text, data: None })).collect()
    }
}

/// Reads a file's lines, and those of whatever it includes.
fn gather(p: &Path, files: &mut Vec<String>, out: &mut Vec<Source>, depth: u32) -> Result<(), String> {
    let name = |p: &Path| p.file_name().unwrap_or_default().to_string_lossy().into_owned();
    if depth > 8 {
        return Err(format!("“{}” includes itself.", name(p)));
    }
    let b = std::fs::read(p).map_err(|e| format!("“{}” can’t be read: {e}.", name(p)))?;
    let file = files.len();
    files.push(p.to_string_lossy().into());
    for mut s in Source::all(&String::from_utf8_lossy(&b), file) {
        let t = s.text.trim().to_string();
        let (word, rest) = t.split_once(char::is_whitespace).unwrap_or((&t, ""));
        match word.to_lowercase().as_str() {
            ".include" => {
                gather(&p.parent().unwrap_or(Path::new("")).join(rest.trim().trim_matches('"')), files, out, depth + 1)?;
                continue;
            }
            ".incbin" => {
                let a = split(rest);
                let other = p.parent().unwrap_or(Path::new("")).join(a.first().unwrap_or(&"").trim_matches('"'));
                let d = std::fs::read(&other).map_err(|e| format!("“{}” can’t be read: {e}.", name(&other)))?;
                // (It can be only part of it: how much to leave off the start, and how much to have.)
                let n = |i: usize, or: usize| a.get(i).and_then(|v| expr::number(v)).map_or(or, |v| v as usize);
                let from = n(1, 0).min(d.len());
                s.data = Some(d[from..from + n(2, d.len()).min(d.len() - from)].to_vec().into());
            }
            _ => {}
        }
        out.push(s);
    }
    Ok(())
}

/// Assembles a whole program.
pub fn assemble_file(p: &Path, outside: &dyn Scope) -> Result<Program, String> {
    let (mut files, mut lines) = (vec![], vec![]);
    gather(p, &mut files, &mut lines, 0)?;
    passes(&lines, files, PROGRAM, false, outside)
}

/// Assembles some source, from an address. `patch` says it's a few instructions and not a program.
pub fn assemble(source: &str, file: &str, at: u32, patch: bool, outside: &dyn Scope) -> Result<Program, String> {
    passes(&Source::all(source, 0), vec![file.into()], at, patch, outside)
}

fn passes(source: &[Source], files: Vec<String>, at: u32, patch: bool, outside: &dyn Scope) -> Result<Program, String> {
    let mut labels = HashMap::new();
    let mut pooled = HashMap::new();
    let mut bases = [Place::default(); COUNT];
    bases[0] = Place { run: at, kept: at };
    // (Things can't be told to be too far from each other until it's known where it all starts.)
    let mut lenient = true;
    for n in 0..20 {
        let mut p = Pass {
            labels, order: vec![], outside, patch, lenient, bases, used: [0; COUNT], section: 0, back: vec![], numbered: HashMap::new(), macros: HashMap::new(), calls: 0, aliases: HashMap::new(),
            pool: Default::default(), pools: [0; COUNT], pooled, pooled_now: HashMap::new(), rows: vec![], out: vec![], last: Sort::Data, index: None, file: 0, line: 0, text: String::new(), depth: 0,
        };
        let before = p.labels.clone();
        let place = |e: (usize, u32, String)| match (source.len(), e.0) {
            (1, _) => e.2,
            (_, 0) => format!("Line {}: {}", e.1, e.2),
            (_, f) => format!("{}, line {}: {}", files[f].rsplit('/').next().unwrap(), e.1, e.2),
        };
        p.run(source).map_err(place)?;
        let rows = p.characters()?;
        p.emit(rows, Sort::Data)?;
        for s in 0..COUNT {
            p.section = s;
            p.flush()?;
        }
        // Now it's known how long everything is, where it all goes.
        let mut next = bases;
        let up = |v: u32| v + 3 & !3;
        let mut kept = at;
        for s in 0..COUNT {
            let run = match s { 0 => at, 1..=3 => up(next[s - 1].run + p.used[s - 1]), 4 => LOW, _ => up(next[4].run + p.used[4]) };
            // (What's cleared doesn't take up any of the file, unless something's kept after it.)
            next[s] = Place { run, kept: if s < 3 { run } else { kept } };
            if !EMPTY[s] {
                kept = up(next[s].kept + p.used[s]);
            }
        }
        lenient = next != bases || n == 0;
        let known = p.order.len();
        if !patch {
            for (s, name) in SECTIONS.iter().enumerate() {
                let b = p.bases[s];
                for (what, v) in [("start", b.run), ("end", b.run + p.used[s]), ("lma", b.kept)] {
                    p.labels.insert(format!("__{name}_{what}"), Label { value: v, place: true });
                }
            }
        }
        let settled = !p.lenient && p.labels == before && next == bases && p.pooled_now == p.pooled;
        if settled {
            let labels = p.order[..known].iter().filter(|o| !o.contains('@') && !o.starts_with(".L")).map(|o| { let l = p.labels[o]; (o.clone(), l.value, l.place) }).collect();
            return Ok(Program { lines: p.out, labels, files, at });
        }
        (labels, pooled, bases) = (p.labels, p.pooled_now, next);
    }
    Err("It never settles: something’s size depends on where it is, and where it is on its size.".into())
}

impl Program {
    pub fn label(&self, n: &str) -> Option<u32> {
        self.labels.iter().find(|l| l.0 == n).map(|l| l.1)
    }
    /// Everything it is, as it's kept.
    pub fn bytes(&self) -> Result<Vec<u8>, String> {
        let mut b = vec![];
        for l in &self.lines {
            let at = l.kept.wrapping_sub(self.at) as usize;
            let end = at.saturating_add(l.bytes.len());
            if end > 1 << 20 {
                return Err(format!("Line {}: there isn’t room for it, at 0x{:08X}.", l.line, l.kept));
            }
            if b.len() < end {
                b.resize(end, 0);
            }
            b[at..end].copy_from_slice(&l.bytes);
        }
        if b.is_empty() { Err("There’s nothing in it.".into()) } else { Ok(b) }
    }
    pub fn start(&self) -> u32 {
        ["_start", "start", "Start"].iter().find_map(|n| self.label(n)).unwrap_or(self.at)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::expr::Nothing;
    use crate::sh2::{Op, decode, disasm};

    #[test]
    fn everything_there_and_back() {
        // Every instruction there is, taken apart and put together again; and all of them known to the processor too.
        let mut known = 0;
        for op in 0..=0xFFFFu16 {
            let i = disasm::disassemble(op, 0x0600_1000, &|_| None);
            assert_eq!(i.text.starts_with(".word"), decode(op).0 == Op::Bad, "{op:04X} {}", i.text);
            let p = assemble(&i.text, "", 0x0600_1000, true, &Nothing).unwrap_or_else(|e| panic!("{op:04X} {}: {e}", i.text));
            assert_eq!(p.bytes().unwrap(), op.to_be_bytes(), "{}", i.text);
            known += !i.text.starts_with('.') as u32;
        }
        assert!(known > 50_000, "{known}");
    }

    #[test]
    fn a_program() {
        let s = r#"
        .equ    Count, 3
        .macro  give reg, value=7
        mov     #\value,\reg
        .endm
_start: mov     #Count,r0           ! a comment
1:      dt      r0; bf 1b           // and another
        mov.l   =0x12345678,r1      /* and
        one over lines */
        mov.l   =__lwram_lma,r2
        give    r3
        give    r4, -1
        .rept   2
        add     r0,r1
        .endr
        .if     Count != 3
        frob
        .else
        mova    table,r0
        .endif
        bra     2f
        mov.w   @(6,r1),r0
        .pool
table:  .word   1, 2
2:      .long   1b, 'A'
        .section .lwram, "ax"
fast:   .byte   1, 'A', "Hi"
        .bss
thing:  .space  12
"#;
        let p = assemble(s, "t.s", PROGRAM, false, &Nothing).unwrap();
        let w: Vec<u16> = p.bytes().unwrap().chunks(2).map(|c| (c[0] as u16) << 8 | c[1] as u16).collect();
        assert_eq!(w[..13], [0xE003, 0x4010, 0x8BFD, 0xD104, 0xD204, 0xE307, 0xE4FF, 0x310C, 0x310C, 0xC703, 0xA006, 0x8513, 0x1234][..13]);
        assert_eq!(w[13..], [0x5678, 0x0600, 0x402C, 1, 2, 0x0600, 0x4002, 0, 0x41, 0x0141, 0x4869][..]);
        assert_eq!(p.label("thing"), Some(0x0600_402C));
        assert_eq!(p.label("fast"), Some(LOW));
        for bad in ["mov.l", "frob r0", "mov #200,r0", "bra 0xB000000", "mov.l @(3,r1),r0", "mov.l @r1", "mov.l nowhere,r0", "and #-1,r0", "add r9", "mov.b @(1,r2),r3", "or #1,r4"] {
            assert!(assemble(bad, "", PROGRAM, true, &Nothing).is_err(), "{bad}");
        }
    }
}
