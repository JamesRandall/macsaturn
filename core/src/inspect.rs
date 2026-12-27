//! The machine described as JSON, for the debugger and for agents; and its video memory as pictures.

use crate::backup;
use crate::bus::{CartKind, INTERRUPTS};
use crate::cd;
use crate::console::Console;
use crate::debug::CPUS;
use crate::disc::{Disc, Kind};
use crate::sh2::Sh2;
use crate::smpc::{BUTTONS, Device, MOUSE_BUTTONS};
use crate::vdp1::COMMANDS;
use crate::vdp2::{LAYERS, WIDEST, spread};
use serde_json::{Value, json};

fn letters(v: u32, names: &str) -> String {
    let n = names.len();
    names.chars().enumerate().map(|(i, c)| if v >> (n - 1 - i) & 1 != 0 { c.to_ascii_uppercase() } else { c.to_ascii_lowercase() }).collect()
}

pub fn registers(c: &Console, slave: bool) -> Value {
    let r = |n: &str, v: u32, bits: u32| json!({"name": n, "value": v, "bits": bits});
    let one = |z: &Sh2, before: &str| -> Vec<Value> {
        let n = |x: &str| format!("{before}{x}");
        (0..16).map(|i| r(&n(&format!("R{i}")), z.r[i], 32))
            .chain([("PC", z.pc), ("PR", z.pr), ("SR", z.sr()), ("GBR", z.gbr), ("VBR", z.vbr), ("MACH", z.mach), ("MACL", z.macl)].map(|(x, v)| r(&n(x), v, if x == "SR" { 16 } else { 32 }))).collect()
    };
    let z = c.cpu(slave);
    let k = &c.bus.scsp.cpu;
    json!({
        "cpu": CPUS[slave as usize], "pc": z.pc, "sr": z.sr(), "flags": letters((z.m as u32) << 3 | (z.q as u32) << 2 | (z.s as u32) << 1 | z.t as u32, "mqst"), "mask": z.mask, "sleeping": z.sleeping, "inSlot": z.in_slot(),
        "instructions": z.instructions, "interrupts": z.interrupts, "exceptions": z.crashes, "main": one(z, ""),
        "other": one(c.cpu(!slave), if slave { "M_" } else { "S_" }), "slaveOn": c.slave_on, "soundOn": c.bus.scsp.running,
        "sound": (0..8).map(|i| r(&format!("K_D{i}"), k.d[i], 32)).chain((0..8).map(|i| r(&format!("K_A{i}"), k.a[i], 32))).chain([r("K_PC", k.pc, 24), r("K_SR", k.sr() as u32, 16)]).collect::<Vec<_>>(),
        "soundFlags": letters(k.sr() as u32 & 31, "xnzvc"),
    })
}

fn chip(z: &Sh2, on: bool) -> Value {
    let k = &z.chip;
    json!({
        "on": on, "pc": z.pc, "sleeping": z.sleeping, "mask": z.mask, "cache": {"on": z.cache.control & 1 != 0, "twoWay": z.cache.control & 8 != 0},
        "timer": {"count": k.frc, "a": k.ocra, "b": k.ocrb, "captured": k.ficr, "control": k.tier, "status": k.ftcsr}, "watchdog": {"count": k.wtcnt, "control": k.wtcsr},
        "divider": {"by": k.dvsr, "answer": k.dvdnt[1], "left": k.dvdnt[0]},
        "dma": k.dma.iter().enumerate().map(|(i, d)| json!({"channel": i, "from": d.source, "to": d.to, "count": d.count, "control": d.control, "on": d.control & 1 != 0 && k.dmaor & 1 != 0, "done": d.control & 2 != 0})).collect::<Vec<_>>(),
    })
}

pub const STAGES: [&str; 4] = ["attack", "decay", "sustain", "release"];

fn slot(c: &Console, i: usize) -> Value {
    let k = &c.bus.scsp.chip;
    let r = &k.regs[i * 16..][..16];
    let s = &k.slots[i];
    let octave = ((r[8] >> 11 & 15) ^ 8) as i32 - 8;
    let hz = 44_100.0 * (octave as f64).exp2() * (1024.0 + (r[8] & 0x3FF) as f64) / 1024.0;
    let source = match r[0] >> 7 & 3 { 0 => if r[0] & 0x10 != 0 { "8-bit samples" } else { "16-bit samples" }, 1 => "noise", _ => "nothing" };
    let (send, pan) = ((r[11] >> 13) as u32, r[11] >> 8 & 31);
    // (Each step of a side's level is 3 dB; and past 15 it's the other side that's turned down.)
    let full = if send == 0 { 0.0 } else { 127.0 * 0.5f64.powi(7 - send as i32) };
    let less = |on: bool| if on { match pan & 15 { 15 => 0.0, n => 0.5f64.powf(n as f64 / 2.0) } } else { 1.0 };
    let heard = s.on || s.level < 900;
    json!({
        "voice": i, "name": format!("Slot {}", i + 1), "kind": source, "phase": if heard { STAGES[s.stage as usize] } else { "off" }, "level": 1023 - s.level.min(1023), "volume": [(full * less(pan < 16)) as u32, (full * less(pan >= 16)) as u32],
        "hz": hz, "output": s.out, "muted": k.muted >> i & 1 != 0, "key": s.on, "address": (r[0] as u32 & 15) << 16 | r[1] as u32, "loopStart": r[2], "loopEnd": r[3], "loop": (["off", "forwards", "backwards", "both ways"][(r[0] >> 5 & 3) as usize]),
        "attack": r[4] & 31, "decay": r[4] >> 6 & 31, "sustain": r[4] >> 11, "release": r[5] & 31, "sustainLevel": r[5] >> 5 & 31, "quiet": r[6] & 255,
        "bend": {"level": r[7] >> 12, "from": [((r[7] >> 6 & 63) as i32 + i as i32) & 31, ((r[7] & 63) as i32 + i as i32) & 31]}, "effect": {"send": r[10] & 7, "to": r[10] >> 3 & 15, "back": r[11] >> 5 & 7},
    })
}

pub fn hardware(c: &Console) -> Value {
    let b = &c.bus;
    let v = &b.vdp2;
    let layers: Vec<Value> = (0..7).map(|i| {
        let about = if i == 0 { Some(("what VDP1’s drawn".to_string(), 0)) } else { v.describe(i) };
        json!({"layer": i, "name": LAYERS[i], "on": about.is_some(), "about": about.as_ref().map(|a| &a.0), "priority": about.as_ref().map(|a| a.1), "hidden": v.hidden >> i & 1 != 0})
    }).collect();
    let picture = json!({
        "width": v.width, "height": v.height, "display": v.on(), "vblank": b.vblank(), "line": b.y, "lines": b.total, "frame": b.frames, "pal": v.pal, "refresh": refresh_rate(c), "interlaced": v.interlaced(), "double": v.double(), "odd": v.odd,
        "colourMode": (["1,024 colours of 15 bits, twice", "2,048 colours of 15 bits", "1,024 colours of 24 bits", "?"][(v.r(0xE) >> 12 & 3) as usize]), "hidden": v.hidden,
    });
    let d = &b.vdp1;
    let sprites = json!({
        "drawing": d.active, "buffer": d.drawing, "at": d.at, "commands": d.commands, "pixels": d.pixels, "system": d.system, "user": d.user, "local": d.local, "wide": d.regs[0] & 1 != 0,
        "registers": d.regs.iter().enumerate().map(|(i, x)| json!({"name": (["TVMR", "FBCR", "PTMR", "EWDR", "EWLR", "EWRR", "ENDR", "", "EDSR", "LOPR", "COPR", "MODR"][i]), "value": x})).filter(|r| r["name"] != "").collect::<Vec<_>>(),
    });
    let s = &b.scu;
    let scu = json!({
        "interrupts": INTERRUPTS.iter().enumerate().filter(|(_, i)| i.0 != "?").map(|(n, i)| json!({"name": i.0, "vector": i.1, "level": i.2, "masked": s.mask >> n.min(15) & 1 != 0, "waiting": s.pending >> n & 1 != 0, "status": s.status >> n & 1 != 0})).collect::<Vec<_>>(),
        "dma": s.dma.iter().enumerate().map(|(i, d)| json!({"level": i, "from": d[0], "to": d[1], "count": d[2], "on": d[4] & 0x100 != 0, "running": s.dma_end[i] != u64::MAX, "list": d[5] >> 24 & 1 != 0, "start": (["vertical blank in", "vertical blank out", "horizontal blank in", "timer 0", "timer 1", "sound request", "drawing end", "at once"][d[5] as usize & 7])})).collect::<Vec<_>>(),
        "timers": {"on": s.timer_mode & 1 != 0, "line": s.t0, "dot": s.t1},
        "dsp": {"running": b.dsp.running, "pc": b.dsp.pc, "steps": b.dsp.steps, "a": b.dsp.a, "p": b.dsp.p, "rx": b.dsp.rx, "ry": b.dsp.ry, "ct": b.dsp.ct, "ra0": b.dsp.ra0, "wa0": b.dsp.wa0, "loops": b.dsp.lop, "top": b.dsp.top},
    });
    let pads: Vec<Value> = b.smpc.ports.iter().map(|p| {
        let names: &[&str] = if p.device == Device::Mouse { &MOUSE_BUTTONS } else { &BUTTONS };
        json!({"kind": p.device.name(), "sticks": p.sticks, "buttons": names.iter().enumerate().filter(|(i, n)| !n.is_empty() && p.buttons >> i & 1 != 0).map(|x| *x.1).collect::<Vec<_>>()})
    }).collect();
    let k = &b.cd;
    let time = k.time();
    let drive = json!({
        "status": k.status(), "time": format!("{:02X}:{:02X}:{:02X}", time[0], time[1], time[2]), "sector": k.fad, "sectors": k.sectors, "command": cd::name(k.last_command), "commands": k.commands, "free": k.free(), "filter": k.to, "hirq": cd::HIRQ.iter().enumerate().filter(|(i, _)| k.hirq >> i & 1 != 0).map(|h| *h.1).collect::<Vec<_>>(),
        "mask": k.mask, "partitions": k.partitions.iter().map(|p| p.len()).collect::<Vec<_>>(), "speed": k.speed, "music": k.music.len(),
    });
    let h = &b.scsp;
    json!({
        "picture": picture, "layers": layers, "sprites": sprites, "scu": scu, "master": chip(&c.master, true), "slave": chip(&c.slave, c.slave_on), "pads": pads, "drive": drive,
        "smpc": {"command": b.smpc.command, "busy": b.smpc.sf, "polls": b.smpc.polls, "clock": crate::smpc::date(b.smpc.clock), "area": b.smpc.area, "wide": b.smpc.wide, "hz": b.hz},
        "sound": {
            "voices": (0..32).map(|i| slot(c, i)).collect::<Vec<_>>(), "running": h.running, "pc": h.cpu.pc, "volume": h.chip.common[0] & 15, "cdMuted": h.chip.no_cd, "effects": h.chip.effects.efreg, "stereo": h.chip.effects.exts,
            "waiting": h.chip.pending,
        },
        "cartridge": {"kind": b.cart_kind.name(), "size": b.cart.len()}, "strays": b.strays,
    })
}
pub fn refresh_rate(c: &Console) -> f64 {
    c.bus.hz as f64 / (c.bus.line_time * c.bus.total as u64) as f64
}

/// VDP1's list of things to draw.
pub fn sprites(c: &Console, most: usize) -> Value {
    let v = &c.bus.vdp1;
    v.list(most).iter().enumerate().map(|(n, (at, k))| {
        let kind = (k[0] & 15) as usize;
        let end = k[0] & 0x8000 != 0;
        let points: Vec<[i16; 2]> = match kind { 0 => vec![[k[6] as i16, k[7] as i16]], 1 if k[0] >> 8 & 15 != 0 => vec![[k[6] as i16, k[7] as i16], [k[8] as i16, k[9] as i16]], 1 => vec![[k[6] as i16, k[7] as i16], [k[10] as i16, k[11] as i16]], 6 => (0..2).map(|i| [k[6 + i * 2] as i16, k[7 + i * 2] as i16]).collect(), 8 | 9 | 10 | 11 => vec![[k[6] as i16, k[7] as i16], [k[10] as i16, k[11] as i16]], _ => (0..4).map(|i| [k[6 + i * 2] as i16, k[7 + i * 2] as i16]).collect() };
        let textured = kind < 4 && !end;
        json!({
            "number": n, "at": at, "name": if end { "The end" } else { COMMANDS.get(kind).copied().unwrap_or("Not a command") }, "end": end, "skipped": k[0] & 0x4000 != 0, "textured": textured, "points": points, "colour": k[3], "address": (k[4] as u32) << 3,
            "width": if textured { (k[5] >> 8 & 63) * 8 } else { 0 }, "height": if textured { k[5] & 255 } else { 0 }, "mode": k[2], "mesh": k[2] & 0x100 != 0, "gouraud": k[2] & 4 != 0, "halfTransparent": k[2] & 3 == 3, "flipX": k[0] & 0x10 != 0, "flipY": k[0] & 0x20 != 0,
            "words": k.iter().map(|w| format!("{w:04X}")).collect::<Vec<_>>().join(" "),
        })
    }).collect()
}

pub fn disc(d: &Disc) -> Value {
    let tracks: Vec<Value> = d.tracks.iter().map(|t| json!({"number": t.number, "kind": if t.kind == Kind::Audio { "audio" } else { "data" }, "start": t.start, "sectors": t.end - t.start})).collect();
    let a = d.about.as_ref();
    json!({
        "serial": a.map_or("", |a| &a.serial), "title": a.map_or("", |a| &a.title), "maker": a.map_or("", |a| &a.maker), "version": a.map_or("", |a| &a.version), "date": a.map_or("", |a| &a.date), "areas": a.map_or("", |a| &a.areas),
        "controls": a.map_or("", |a| &a.controls), "region": a.map(|a| a.region(crate::disc::Region::America).name()), "boot": a.and_then(|a| a.first.as_ref()), "start": a.map(|a| a.start), "saturn": a.is_some(), "label": d.label, "tracks": tracks,
        "path": d.path.as_ref().map(|p| p.to_string_lossy()), "sectors": d.end(),
    })
}

/// What's kept in a backup memory.
pub fn card(m: &[u8]) -> Value {
    let size = backup::block(m);
    let saves: Vec<Value> = backup::list(m).iter().map(|s| {
        let [y, month, d, _, h, min, _] = crate::smpc::date(315_532_800 + s.date as u64 * 60);
        json!({"name": s.name, "comment": s.comment, "language": s.language, "size": s.size, "blocks": s.blocks.len(), "date": format!("{y}-{month:02}-{d:02} {h:02}:{min:02}")})
    }).collect();
    json!({"formatted": backup::formatted(m), "saves": saves, "free": if backup::formatted(m) { backup::free(m) } else { 0 }, "blocks": m.len() / size.max(1), "blockSize": size, "size": m.len()})
}
pub fn has_backup(c: &Console, slot: usize) -> bool {
    slot == 0 || c.bus.cart_kind == CartKind::Backup
}

/// Video memory as a picture: `screen`, `layer`, `sprite`, `framebuffer`, `cells`, `palette` or `bitmap`. RGBA, clear where there's nothing.
pub fn picture(c: &Console, what: &str, a: &Value) -> Result<(usize, usize, Vec<u32>), String> {
    let (v, d) = (&c.bus.vdp2, &c.bus.vdp1);
    let number = |k: &str, or: u64| a[k].as_u64().unwrap_or(or) as usize;
    Ok(match what {
        "screen" => (v.width, v.height, (0..v.height).flat_map(|y| v.picture[y * WIDEST..][..v.width].iter().map(|p| p | 0xFF00_0000)).collect()),
        "layer" => {
            let n = a["layer"].as_str().unwrap_or("NBG0");
            let i = LAYERS.iter().position(|l| l.eq_ignore_ascii_case(n)).ok_or(format!("There’s no layer “{n}”: they’re {}.", LAYERS.join(", ")))?;
            if i == 0 {
                return picture(c, "framebuffer", a);
            }
            if v.describe(i).is_none() {
                return Err(format!("{} is off.", LAYERS[i]));
            }
            let (w, h, p) = v.whole(i, number("most", 1024).clamp(64, 4096) as u32);
            (w as usize, h as usize, p)
        }
        "palette" => (32, 64, (0..2048).map(|i| v.colour(i) | 0xFF00_0000).collect()),
        // The one that's shown, or with "drawing" the other.
        "framebuffer" => {
            let f = &d.frames[if a["drawing"].as_bool().unwrap_or(false) { d.drawing } else { 1 - d.drawing }];
            let bytes = d.regs[0] & 1 != 0;
            let w = if bytes { 1024 } else { 512 };
            let base = (v.r(0xE4) as usize & 0x70) << 4;
            let tell = |p: u16| if p == 0 { 0 } else if p & 0x8000 != 0 && !bytes { spread(p) & 0xFF_FFFF | 0xFF00_0000 } else { v.colour((base + (p as usize & if bytes { 255 } else { 0x7FF })) & 0x7FF) | 0xFF00_0000 };
            (w, 256, (0..w * 256).map(|i| tell(if bytes { f[i / 2] >> (8 * (!i & 1)) & 255 } else { f[i] })).collect())
        }
        "sprite" => {
            let l = d.list(number("number", 0) + 1);
            let k = l.get(number("number", 0)).filter(|k| k.1[0] & 0x800C == 0).ok_or("That isn’t a sprite.")?;
            let (w, h, p) = d.picture(&k.1);
            if w * h == 0 {
                return Err("It has no size.".into());
            }
            let base = (v.r(0xE4) as usize & 0x70) << 4;
            (w, h, p.iter().map(|p| p.map_or(0, |p| if p & 0x8000 != 0 { spread(p) & 0xFF_FFFF | 0xFF00_0000 } else { v.colour((base + (p as usize & 0x7FF)) & 0x7FF) | 0xFF00_0000 })).collect())
        }
        "cells" => {
            let (across, down) = (number("columns", 32).clamp(1, 128), number("rows", 32).clamp(1, 256));
            let depth = match number("colours", 16) { 0..=16 => 0, 17..=256 => 1, 257..=2048 => 2, 2049..=32768 => 3, _ => 4 };
            (across * 8, down * 8, v.characters(number("address", 0) as u32 & 0x7_FFFF, depth, number("palette", 0) * if depth == 0 { 16 } else { 256 }, across, down))
        }
        // VDP1's memory straight across, for finding its pictures.
        "bitmap" => {
            let (w, h) = (number("width", 64).clamp(8, 1024), number("height", 256).clamp(1, 1024));
            let (at, colours, palette) = (number("address", 0), number("colours", 16), number("palette", 0) * 16);
            let word = |i: usize| d.vram[i / 2 & 0x3_FFFF];
            (w, h, (0..w * h).map(|i| match colours {
                0..=16 => v.colour((palette + (word(at + i / 2) >> (4 * (!i & 1) + 8 * (!(at + i / 2) & 1)) & 15) as usize) & 0x7FF),
                17..=256 => v.colour((palette + (word(at + i) >> (8 * (!(at + i) & 1)) & 255) as usize) & 0x7FF),
                _ => spread(word(at + i * 2)),
            } | 0xFF00_0000).collect())
        }
        _ => return Err(format!("There’s no picture of “{what}”: it’s screen, layer, sprite, framebuffer, cells, bitmap or palette.")),
    })
}
