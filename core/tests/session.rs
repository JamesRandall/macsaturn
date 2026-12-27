//! The debugger, going back in time, and everything else that's a command.

use saturn_core::console::Stop;
use saturn_core::session::{Session, lone_command};
use serde_json::{Value, json};

fn busy() -> Session {
    let mut s = Session::new(&[]).unwrap();
    ok(&mut s, "load_program", json!({"path": concat!(env!("CARGO_MANIFEST_DIR"), "/tests/busy.s")}));
    s
}
fn ok(s: &mut Session, n: &str, a: Value) -> Value {
    s.command(n, &a).unwrap_or_else(|e| panic!("{n} {a}: {e}"))
}
fn frames(s: &mut Session, n: usize) {
    for _ in 0..n {
        while s.run(1 << 20) != Stop::Frame {}
    }
}
/// Runs until the debugger stops it, and says why.
fn stop(s: &mut Session) -> String {
    for _ in 0..600 {
        if s.run(1 << 20) == Stop::Debugger {
            return ok(s, "stop_reason", json!({}))["text"].as_str().unwrap().into();
        }
    }
    panic!("It never stopped.");
}
fn pc(s: &mut Session) -> u64 {
    ok(s, "registers", json!({}))["pc"].as_u64().unwrap()
}
fn at(s: &mut Session, name: &str) -> u64 {
    ok(s, "evaluate", json!({"expression": name}))["value"].as_u64().unwrap()
}

#[test]
fn breakpoints() {
    let mut s = busy();
    let (vblank, second, count) = (at(&mut s, "vblank"), at(&mut s, "second"), at(&mut s, "COUNT"));
    ok(&mut s, "add_breakpoint", json!({"address": "vblank", "ignore": 2}));
    assert_eq!(stop(&mut s), "The first processor reached vblank");
    assert_eq!((pc(&mut s), at(&mut s, "l[COUNT]")), (vblank, 2));
    ok(&mut s, "delete_breakpoint", json!({"all": true}));

    // The second processor's: it's followed, once it's stopped there.
    let mut s = busy();
    ok(&mut s, "add_breakpoint", json!({"address": "second"}));
    assert_eq!(stop(&mut s), "The second processor reached second");
    assert_eq!((pc(&mut s), ok(&mut s, "status", json!({}))["cpu"].as_str().unwrap()), (second, "slave"));
    ok(&mut s, "step", json!({}));
    stop(&mut s);
    assert_eq!(pc(&mut s), second + 2);
    ok(&mut s, "delete_breakpoint", json!({"all": true}));

    // Writes, by a processor or by what copies for it.
    ok(&mut s, "add_breakpoint", json!({"kind": "write", "address": "COUNT", "length": 4, "condition": "l[COUNT] == 4"}));
    assert_eq!(stop(&mut s), "vblank+0x8 wrote 0x00000004 to COUNT (it was 0x00000003)");
    ok(&mut s, "delete_breakpoint", json!({"all": true}));
    ok(&mut s, "add_breakpoint", json!({"kind": "write", "address": 0x25E0_0010u32, "length": 2}));
    assert!(stop(&mut s).starts_with("SCU DMA wrote 0x"));
    ok(&mut s, "delete_breakpoint", json!({"all": true}));

    ok(&mut s, "add_breakpoint", json!({"kind": "interrupt", "source": "vblank-in", "cpu": "master"}));
    assert!(stop(&mut s).starts_with("VBlank-IN at "));
    ok(&mut s, "delete_breakpoint", json!({"all": true}));
    ok(&mut s, "add_breakpoint", json!({"kind": "scanline", "address": 100}));
    assert!(stop(&mut s).starts_with("The picture got to line 100"));
    assert_eq!(at(&mut s, "scanline"), 100);
    ok(&mut s, "delete_breakpoint", json!({"all": true}));

    // One that only says something.
    ok(&mut s, "add_breakpoint", json!({"address": "vblank", "log": "{l[COUNT]}"}));
    frames(&mut s, 3);
    let l = ok(&mut s, "log", json!({}));
    assert_eq!(l["lines"].as_array().unwrap().len(), 2, "{l}");
    ok(&mut s, "delete_breakpoint", json!({"all": true}));

    // Nonsense to run.
    ok(&mut s, "add_breakpoint", json!({"kind": "crash"}));
    let from = at(&mut s, "loop");
    ok(&mut s, "poke", json!({"address": from, "hex": "FFFF"}));
    assert_eq!(stop(&mut s), "Illegal instruction at loop");
    assert!(s.command("add_breakpoint", &json!({"address": count + 1})).is_err());
}

#[test]
fn steps_there_and_back() {
    let mut s = busy();
    ok(&mut s, "add_breakpoint", json!({"address": "vblank", "ignore": 3}));
    stop(&mut s);
    ok(&mut s, "delete_breakpoint", json!({"all": true}));
    let mut been = vec![];
    for _ in 0..40 {
        been.push((pc(&mut s), ok(&mut s, "registers", json!({}))["main"].to_string()));
        ok(&mut s, "step", json!({}));
        stop(&mut s);
    }
    for b in been.iter().rev() {
        ok(&mut s, "back", json!({}));
        assert_eq!((pc(&mut s), ok(&mut s, "registers", json!({}))["main"].to_string()), *b);
    }
    // Over a call, and out of one.
    let mut s = busy();
    ok(&mut s, "add_breakpoint", json!({"address": "_start"}));
    stop(&mut s);
    let start = pc(&mut s);
    for _ in 0..7 {
        ok(&mut s, "step", json!({"kind": "over"}));
        stop(&mut s);
    }
    assert_eq!(pc(&mut s), start + 16);
    let mut s = busy();
    ok(&mut s, "add_breakpoint", json!({"address": "setuint"}));
    stop(&mut s);
    let c = ok(&mut s, "call_stack", json!({}));
    assert_eq!((c[1]["pc"].as_u64(), c[1]["line"].as_u64()), (Some(start + 12), Some(8)), "{c}");
    ok(&mut s, "step", json!({"kind": "out"}));
    stop(&mut s);
    assert_eq!(pc(&mut s), start + 16);
    // By lines of the source.
    ok(&mut s, "step", json!({"kind": "line_over"}));
    stop(&mut s);
    let p = ok(&mut s, "status", json!({}));
    assert!(p["pc"].as_u64().unwrap() > start + 16);
}

#[test]
fn back_in_time() {
    let mut s = busy();
    frames(&mut s, 90);
    let n = at(&mut s, "l[COUNT]");
    let picture = s.console.bus.vdp2.picture.clone();
    let now = ok(&mut s, "timeline", json!({}))["now"].as_u64().unwrap();
    s.input(0, 1, 0x400, [128, 128, 0, 0], [0; 2]);
    frames(&mut s, 60);
    assert!(at(&mut s, "l[COUNT]") > n + 50);
    ok(&mut s, "go_to", json!({"at": now}));
    assert_eq!(at(&mut s, "l[COUNT]"), n);
    assert!(s.console.bus.vdp2.picture == picture);
    // Backwards to where something was written.
    frames(&mut s, 5);
    let n = at(&mut s, "l[COUNT]");
    ok(&mut s, "add_breakpoint", json!({"kind": "write", "address": "COUNT", "length": 4}));
    ok(&mut s, "reverse_continue", json!({}));
    assert_eq!(at(&mut s, "l[COUNT]"), n - 1);
    ok(&mut s, "reverse_continue", json!({}));
    assert_eq!(at(&mut s, "l[COUNT]"), n - 2);
    assert_eq!(stop(&mut s), format!("vblank+0x8 wrote 0x{:08X} to COUNT (it was 0x{:08X})", n - 1, n - 2));
}

#[test]
fn looking_and_changing() {
    let mut s = busy();
    frames(&mut s, 80);
    ok(&mut s, "poke", json!({"address": "0x06080000", "text": "Find me"}));
    assert_eq!(ok(&mut s, "search", json!({"text": "Find me"}))["addresses"], json!([0x0608_0000]));
    ok(&mut s, "assemble", json!({"address": 0x0608_0000, "source": "1: bra 1b\n nop", "write": true}));
    let d = ok(&mut s, "disassemble", json!({"address": 0x0608_0000, "count": 2}));
    assert!(d[0]["text"].as_str().unwrap().starts_with("bra ") && d[0]["target"] == 0x0608_0000, "{d}");
    ok(&mut s, "set_register", json!({"name": "s_r3", "value": 77}));
    assert_eq!(at(&mut s, "s_r3 + 1"), 78);
    for space in ["cpu", "low", "high", "vdp1", "framebuffer", "shown", "vdp2", "cram", "sound", "backup", "bios", "cache"] {
        let a = if space == "cpu" { 0x0020_0100 } else { 0x100 };
        ok(&mut s, "poke", json!({"space": space, "address": a, "hex": "123456"}));
        assert_eq!(ok(&mut s, "peek", json!({"space": space, "address": a, "length": 3}))["hex"], "123456", "{space}");
    }
    for n in ["hardware", "sprites", "call_stack", "status", "timeline", "options", "trace", "profile", "source_files"] {
        ok(&mut s, n, json!({}));
    }
    let h = ok(&mut s, "hardware", json!({}));
    assert_eq!((h["sound"]["voices"].as_array().unwrap().len(), h["sound"]["voices"][0]["key"].as_bool(), h["slave"]["on"].as_bool()), (32, Some(true), Some(true)));
    for (cpu, n) in [("sound", 8), ("dsp", 8), ("slave", 8)] {
        assert_eq!(ok(&mut s, "disassemble", json!({"cpu": cpu, "count": n})).as_array().unwrap().len(), 8);
    }
    ok(&mut s, "profile", json!({"on": true}));
    ok(&mut s, "trace", json!({"on": true}));
    frames(&mut s, 2);
    let p = ok(&mut s, "profile", json!({"on": false}));
    assert!(p["functions"].as_array().unwrap().iter().any(|f| f["name"] == "second"), "{p}");
    assert_eq!(ok(&mut s, "trace", json!({"on": false, "count": 5}))["lines"].as_array().unwrap().len(), 5);
}

#[test]
fn saves_and_cartridges() {
    let dir = std::env::temp_dir().join(format!("macsaturn-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = |n: &str| dir.join(n).to_string_lossy().into_owned();
    let mut raw = b"Vmem".to_vec();
    raw.resize(64, 0);
    raw[16..20].copy_from_slice(b"GAME");
    raw[44..48].copy_from_slice(&5u32.to_be_bytes());
    raw.extend(b"hello");
    std::fs::write(f("a.bup"), &raw).unwrap();
    let mut s = busy();
    let c = ok(&mut s, "import_save", json!({"path": f("a.bup")}));
    assert_eq!((c["saves"][0]["name"].as_str(), c["saves"][0]["size"].as_u64()), (Some("GAME"), Some(5)));
    assert!(ok(&mut s, "card", json!({"slot": 2})).is_null());
    ok(&mut s, "options", json!({"cartridge": "backup"}));
    ok(&mut s, "import_save", json!({"slot": 2, "path": f("a.bup")}));
    // Off and on again, both are still there.
    ok(&mut s, "power_cycle", json!({}));
    for slot in 1..=2 {
        assert_eq!(ok(&mut s, "card", json!({"slot": slot}))["saves"].as_array().unwrap().len(), 1);
    }
    ok(&mut s, "export_save", json!({"slot": 2, "name": "GAME", "path": f("b.bup")}));
    assert!(std::fs::read(f("b.bup")).unwrap().ends_with(b"hello"));
    assert_eq!(ok(&mut s, "delete_save", json!({"name": "GAME"}))["saves"], json!([]));
    lone_command("new_card", &json!({"path": f("new")})).unwrap();
    assert_eq!(lone_command("card", &json!({"path": f("new")})).unwrap()["formatted"], true);
    // Regions, and a whole state to a console that's set up otherwise.
    ok(&mut s, "options", json!({"region": "europe", "cartridge": "ram4"}));
    ok(&mut s, "power_cycle", json!({}));
    assert_eq!(ok(&mut s, "status", json!({}))["pal"], true);
    frames(&mut s, 3);
    let state = s.console.save_state();
    let mut t = Session::new(&[]).unwrap();
    t.load_state(&state).unwrap();
    let u = ok(&mut t, "status", json!({}));
    assert_eq!((u["region"].as_str(), u["cartridge"].as_str()), (Some("Europe"), Some("ram4")));
    assert!(Session::new(&[1, 2, 3]).is_err());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn included_programs() {
    let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../resources/programs");
    let mut found = 0;
    std::thread::scope(|t| {
        for f in std::fs::read_dir(folder).unwrap().flatten().map(|f| f.path()).filter(|p| p.extension().is_some_and(|e| e == "s")) {
            found += 1;
            t.spawn(move || {
                let mut s = Session::new(&[]).unwrap();
                ok(&mut s, "options", json!({"fastBoot": true, "rewind": false}));
                ok(&mut s, "load_program", json!({"path": f}));
                ok(&mut s, "add_breakpoint", json!({"kind": "crash"}));
                let (mut loudest, mut heard) = (0, vec![]);
                // Everything pressed, one after another, for half a minute.
                for frame in 0..1800u32 {
                    let b = if frame % 60 < 30 && frame > 300 { 8 << (frame / 60 % 13) } else { 0 };
                    s.input(0, 1, b, [128, 128, 0, 0], [0; 2]);
                    s.input(1, 1, b.rotate_left(3), [128, 128, 0, 0], [0; 2]);
                    while match s.run(1 << 20) { Stop::Debugger => panic!("{f:?}: {}", s.command("stop_reason", &json!({})).unwrap()), r => r != Stop::Frame } {}
                    heard.clear();
                    s.console.take_audio(&mut heard);
                    loudest = heard.iter().map(|v| v.unsigned_abs()).fold(loudest, u16::max);
                }
                let (p, w, h) = s.picture();
                let colours: std::collections::HashSet<_> = p.iter().collect();
                assert!((w, h) == (320, 224) && colours.len() > 60 && loudest > 2000 && loudest < 32000, "{f:?}: {} colours, {loudest}", colours.len());
            });
        }
    });
    assert_eq!(found, 3);
}

#[test]
fn a_disc_from_source() {
    let to = std::env::temp_dir().join(format!("macsaturn-{}.iso", std::process::id()));
    let to = to.to_str().unwrap();
    lone_command("build", &json!({"path": concat!(env!("CARGO_MANIFEST_DIR"), "/../resources/programs/Hello.s"), "to": to})).unwrap();
    let d = lone_command("disc", &json!({"path": to})).unwrap();
    assert_eq!((&d["saturn"], &d["title"], &d["serial"], &d["boot"]), (&json!(true), &json!("Hello"), &json!("HELLO"), &json!("0.BIN")));
    let mut s = Session::new(&[]).unwrap();
    s.command("options", &json!({"fastBoot": true})).unwrap();
    s.command("insert_disc", &json!({"path": to, "restart": true})).unwrap();
    std::fs::remove_file(to).unwrap();
    while s.console.seconds() < 4.0 {
        s.run(1_000_000);
    }
    let (p, _, _) = s.picture();
    assert!(p.iter().collect::<std::collections::HashSet<_>>().len() > 30);
    // The sound processor's code, with what's before it.
    s.command("disassemble", &json!({"cpu": "sound", "before": 4, "count": 8})).unwrap();
}
