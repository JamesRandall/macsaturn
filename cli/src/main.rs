//! macsaturn-cli: the console without a window.

use serde_json::{json, Value};
use saturn_core::session::{Session, kind, lone_command};
use saturn_core::console::Stop;
use saturn_core::smpc::BUTTONS;
use std::path::Path;
use std::process::exit;

const HELP: &str = "\
macsaturn-cli: a Sega Saturn without a window.

  macsaturn-cli run [FILE] [options]     Run a disc (cue, iso, chd, ccd, mds…) or a program (s, elf, bin)
      --bios FILE           Your own 512K BIOS (MacSaturn’s own otherwise)
      --program             It’s a program whatever it’s called: it goes at 0x06004000
      --region NAME         auto, japan, america or europe
      --cartridge KIND      none, backup, ram1 or ram4
      --seconds N           Emulated seconds to run (10)
      --press AT:BUTTON[+BUTTON][:FOR]   Hold buttons at a time, for so many seconds (0.1). Repeatable
      --analogue            The 3D Control Pad and not the plain one
      --screenshot FILE     Write the last frame, as a PNG
      --layer NAME FILE     Write one of the layers, as a PNG: NBG0 to NBG3, RBG0, RBG1 or Sprites
      --wav FILE            Write the sound
      --state FILE          Write a save state at the end
      --from FILE           Start from a save state
      --log ADDRESS=TEXT    A log point: prints TEXT, with its {expressions}, each time ADDRESS runs
      --slow-boot           Show the first screen for as long as the app does
  macsaturn-cli info DISC                What’s on a disc
  macsaturn-cli files DISC [FOLDER]      List its files
  macsaturn-cli extract DISC FILE TO     Copy a file off it
  macsaturn-cli build SOURCE TO          Assemble a program: to a disc, if TO’s an .iso
  macsaturn-cli disassemble FILE [ADDRESS] [COUNT]   A program’s code, from its start
  macsaturn-cli bench FILE [SECONDS]     How fast it runs";

fn fail<T>(e: impl std::fmt::Display) -> T {
    eprintln!("macsaturn-cli: {e}");
    exit(1)
}

fn command(s: &mut Session, name: &str, a: Value) -> Value {
    s.command(name, &a).unwrap_or_else(fail)
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let arg = |i: usize| a.get(i).map(|s| s.as_str()).unwrap_or_else(|| { println!("{HELP}"); exit(2) });
    let print = |v: Result<Value, String>| println!("{}", serde_json::to_string_pretty(&v.unwrap_or_else(fail)).unwrap());
    match arg(0) {
        "run" => run(&a[1..], None),
        "bench" => run(&a[1..2.min(a.len())], Some(a.get(2).and_then(|s| s.parse().ok()).unwrap_or(30.0))),
        "info" => print(lone_command("disc", &json!({"path": arg(1)}))),
        "files" => {
            let l = lone_command("disc_files", &json!({"path": arg(1), "directory": a.get(2)})).unwrap_or_else(fail);
            for f in l.as_array().unwrap() {
                let size = if f["folder"] == true { "folder".into() } else { f["size"].to_string() };
                println!("{size:>10}  {}", f["name"].as_str().unwrap());
            }
        }
        "extract" => print(lone_command("extract", &json!({"path": arg(1), "file": arg(2), "to": arg(3)}))),
        "build" => print(lone_command("build", &json!({"path": arg(1), "to": arg(2)}))),
        "disassemble" => {
            let mut s = Session::new(&[]).unwrap_or_else(fail);
            let start = command(&mut s, "load_program", json!({"path": arg(1)}))["entry"].clone();
            command(&mut s, "add_breakpoint", json!({"address": start}));
            while s.run(1_000_000) != Stop::Debugger && s.console.seconds() < 20.0 {}
            let at = a.get(2).map_or(json!("pc"), |x| json!(x));
            let n: u32 = a.get(3).and_then(|n| n.parse().ok()).unwrap_or(32);
            for l in command(&mut s, "disassemble", json!({"address": at, "count": n})).as_array().unwrap() {
                if let Some(n) = l["symbol"].as_str() {
                    println!("{n}:");
                }
                println!("  {:08X}  {}  {}", l["address"].as_u64().unwrap(), l["hex"].as_str().unwrap(), l["text"].as_str().unwrap());
            }
        }
        "help" | "--help" | "-h" => println!("{HELP}"),
        c => fail(format!("There’s no “{c}” command. Try “macsaturn-cli help”.")),
    }
}

fn run(a: &[String], bench: Option<f64>) {
    let (mut file, mut bios, mut seconds, mut options, mut program, mut pad) = (None, None, bench.unwrap_or(10.0), json!({"fastBoot": true}), false, 1);
    let (mut shot, mut layer, mut wav, mut state, mut from) = (None, None, None, None, None);
    let (mut presses, mut logs) = (Vec::new(), Vec::new());
    let mut it = a.iter();
    while let Some(x) = it.next() {
        let mut next = || it.next().cloned().unwrap_or_else(|| fail(format!("{x} needs something after it.")));
        match x.as_str() {
            "--bios" => bios = Some(next()),
            "--program" => program = true,
            "--region" => options["region"] = json!(next()),
            "--cartridge" => options["cartridge"] = json!(next()),
            "--analogue" => pad = 2,
            "--seconds" => seconds = next().parse().unwrap_or_else(fail),
            "--screenshot" => shot = Some(next()),
            "--layer" => layer = Some((next(), next())),
            "--wav" => wav = Some(next()),
            "--state" => state = Some(next()),
            "--from" => from = Some(next()),
            "--log" => logs.push(next()),
            "--slow-boot" => options["fastBoot"] = json!(false),
            "--press" => {
                let p = next();
                let w: Vec<&str> = p.split(':').collect();
                let at: f64 = w[0].parse().unwrap_or_else(fail);
                let mut mask = 0u16;
                for b in w.get(1).copied().unwrap_or("").split('+') {
                    mask |= 1 << BUTTONS.iter().position(|x| !x.is_empty() && *x == b).unwrap_or_else(|| fail(format!("“{b}” isn’t a button: {}", BUTTONS[3..].join(", "))));
                }
                presses.push((at, at + w.get(2).map_or(0.1, |s| s.parse().unwrap_or_else(fail)), mask));
            }
            o if o.starts_with("--") => fail(format!("There’s no {o} option.")),
            f => file = Some(f.to_string()),
        }
    }
    let rom = bios.map_or(vec![], |b| std::fs::read(b).unwrap_or_else(fail));
    let mut s = Session::new(&rom).unwrap_or_else(fail);
    s.rewind.enabled = false;
    command(&mut s, "options", options);
    match &file {
        Some(f) if program || kind(Path::new(f)) == "program" => command(&mut s, "load_program", json!({"path": f})),
        Some(f) => command(&mut s, "insert_disc", json!({"path": f, "restart": true})),
        None => command(&mut s, "power_cycle", json!({})),
    };
    if let Some(f) = from {
        s.load_state(&std::fs::read(f).unwrap_or_else(fail)).unwrap_or_else(fail);
    }
    for l in logs {
        let (at, text) = l.split_once('=').unwrap_or_else(|| fail("A log point is ADDRESS=TEXT."));
        command(&mut s, "add_breakpoint", json!({"address": at, "log": text}));
    }
    let end = s.console.seconds() + seconds;
    let start = std::time::Instant::now();
    let (mut sound, mut logged) = (Vec::new(), 0);
    while s.console.seconds() < end {
        let t = s.console.seconds();
        let held = presses.iter().filter(|p| t >= p.0 && t < p.1).fold(0, |m, p| m | p.2);
        s.input(0, pad, held, [128, 128, 0, 0], [0; 2]);
        if s.run(1_000_000) == Stop::Debugger {
            break;
        }
        if wav.is_some() { s.console.take_audio(&mut sound) } else { s.console.bus.scsp.out.clear() }
        let l = command(&mut s, "log", json!({"since": logged}));
        for l in l["lines"].as_array().unwrap() {
            println!("[{:.3}] {}", l["seconds"].as_f64().unwrap(), l["text"].as_str().unwrap());
        }
        logged = l["last"].as_u64().unwrap();
    }
    let took = start.elapsed().as_secs_f64();
    if bench.is_some() {
        println!("{seconds} seconds in {took:.2}: {:.1}x real time, {:.0} MIPS", seconds / took, s.console.position() as f64 / took / 1e6);
    }
    if let Some(p) = shot {
        command(&mut s, "save_picture", json!({"path": p}));
    }
    if let Some((l, p)) = layer {
        command(&mut s, "save_picture", json!({"what": "layer", "layer": l, "path": p}));
    }
    if let Some(p) = wav {
        let n = sound.len() as u32 * 2;
        let mut w = b"RIFF".to_vec();
        w.extend((n + 36).to_le_bytes());
        w.extend(b"WAVEfmt \x10\0\0\0\x01\0\x02\0");
        w.extend(44100u32.to_le_bytes());
        w.extend(176400u32.to_le_bytes());
        w.extend(b"\x04\0\x10\0data");
        w.extend(n.to_le_bytes());
        w.extend(sound.iter().flat_map(|v| v.to_le_bytes()));
        std::fs::write(p, w).unwrap_or_else(fail);
    }
    if let Some(p) = state {
        std::fs::write(p, s.console.save_state()).unwrap_or_else(fail);
    }
}
