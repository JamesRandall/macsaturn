#if canImport(CoreGraphics)
import CoreGraphics
#endif
import Foundation
import SaturnKit

public protocol ToolProvider: AnyObject {
    var toolList: [[String: Any]] { get }
    func call(_ name: String, _ arguments: [String: Any]) -> [String: Any]
}

public func textResult(_ s: String) -> [String: Any] { ["content": [["type": "text", "text": s]]] }
public func errorResult(_ s: String) -> [String: Any] { ["content": [["type": "text", "text": s]], "isError": true] }
func imageResult(_ png: Data, _ text: String) -> [String: Any] {
    ["content": [["type": "image", "data": png.base64EncodedString(), "mimeType": "image/png"], ["type": "text", "text": text]]]
}

public let agentInstructions = """
MacSaturn is a Sega Saturn with a full debugger. Load a disc image, an ELF or SH-2 assembly source with open; let it run with run or press; \
and look at it with screenshot. Buttons: up down left right a b c x y z l r start. \
Everything is exact and repeatable: keep and restore take instant snapshots, and rewind, step_back and reverse_continue go back in time. \
Addresses are 32 bits, and can be numbers, hex strings ("0x06004000"), symbols, or expressions ("r4 + 16"). There’s a megabyte of fast RAM at 0x06000000 and one of slower at 0x00200000; \
adding 0x20000000 goes past the cache. Sound RAM is at 0x25A00000, VDP1’s memory (sprites) at 0x25C00000, VDP2’s (backgrounds) at 0x25E00000 and its colours at 0x25F00000. \
There are two SH-2 processors, master and slave: give a tool a cpu, or follow one. \
In expressions b[a] is a byte of memory, w[a] a word and l[a] a long word, high byte first. A stopped console stays stopped until continue, step or run.
"""

/// The tools agents get. Most are the core's own commands, described.
public final class SaturnTools: ToolProvider {
    typealias Args = [String: Any]
    struct Tool {
        let name: String
        let about: String
        var properties: [String: [String: Any]] = [:]
        var required: [String] = []
        let run: (SaturnTools, Args) throws -> [String: Any]
    }

    let machine: AgentMachine

    public init(machine: AgentMachine) { self.machine = machine }

    public var toolList: [[String: Any]] {
        Self.tools.map { ["name": $0.name, "description": $0.about,
                          "inputSchema": ["type": "object", "properties": $0.properties, "required": $0.required] as [String: Any]] }
    }

    public func call(_ name: String, _ arguments: [String: Any]) -> [String: Any] {
        guard let t = Self.tools.first(where: { $0.name == name }) else { return errorResult("There's no tool called \(name).") }
        if let missing = t.required.first(where: { arguments[$0] == nil || arguments[$0] is NSNull }) { return errorResult("\(name) needs “\(missing)”.") }
        do { return try t.run(self, arguments) } catch { return errorResult(error.localizedDescription) }
    }

    // MARK: Helpers

    static func text(_ d: String) -> [String: Any] { ["type": "string", "description": d] }
    static func number(_ d: String) -> [String: Any] { ["type": "number", "description": d] }
    static func flag(_ d: String) -> [String: Any] { ["type": "boolean", "description": d] }
    static func address(_ d: String) -> [String: Any] { ["type": ["string", "integer"], "description": d + " A number, hex, a symbol or an expression."] }
    static func choice(_ d: String, _ c: [String]) -> [String: Any] { ["type": "string", "enum": c, "description": d] }
    static let buttons: [String: Any] = ["type": "array", "items": ["type": "string", "enum": PadButtons.names.filter { !$0.isEmpty }], "description": "Buttons to hold, together"]

    static func hex(_ v: Any?) -> String { String(format: "0x%08X", UInt32(truncatingIfNeeded: (v as? NSNumber)?.int64Value ?? 0)) }

    /// JSON, with addresses as people write them.
    static func pretty(_ v: Any) -> [String: Any] {
        let keys: Set = ["address", "pc", "value", "function", "target", "sp", "entry", "start", "vbr"]
        func tidy(_ v: Any, _ key: String?) -> Any {
            if let d = v as? [String: Any] {
                // (Of DMA: elsewhere "from" and "to" aren't addresses.)
                let copies = d["from"] != nil && d["to"] != nil && d["count"] != nil
                return Dictionary(uniqueKeysWithValues: d.map { ($0.key, tidy($0.value, copies && ["from", "to"].contains($0.key) ? "address" : $0.key)) })
            }
            if let a = v as? [Any] { return a.map { tidy($0, key == "addresses" ? "address" : nil) } }
            if let key, keys.contains(key), let n = v as? NSNumber { return hex(n) }
            return v
        }
        let t = tidy(v, nil)
        guard JSONSerialization.isValidJSONObject(t), let d = try? JSONSerialization.data(withJSONObject: t, options: [.sortedKeys, .withoutEscapingSlashes, .prettyPrinted]) else {
            return textResult(t is NSNull ? "Done." : "\(t)")
        }
        return textResult(String(decoding: d, as: UTF8.self))
    }

    func command(_ name: String, _ a: Args = [:]) throws -> Any { try machine.use { try $0.command(name, a) } }

    /// Where it is now, in a line or two.
    func place(_ why: [String: Any]?) throws -> [String: Any] {
        let s = try machine.use { s -> String in
            let st = s.object("status")
            let d = s.list("disassemble", ["count": 1]).first ?? [:]
            let place = (st["place"] as? String).map { " (\($0))" } ?? ""
            return (st["cpu"] as? String == "slave" ? "slave " : "") + "\(Self.hex(st["pc"]))\(place): \(d["text"] as? String ?? "")\nframe \(st["frame"] ?? 0), \(String(format: "%.3f", st["seconds"] as? Double ?? 0)) s"
        }
        let head = (why?["text"] as? String).map { $0 + "\n" } ?? ""
        return textResult(head + s)
    }

    func run(_ seconds: Double, buttons: [String]? = nil, port: Int = 1, sticks: [Int]? = nil, move: (Int, Int)? = nil) throws -> [String: Any]? {
        let port = max(0, min(1, port - 1))
        var pad: PadState?
        if buttons != nil || sticks != nil || move != nil {
            // (On whatever's plugged in there.)
            let there = try machine.use { ($0.object("hardware")["pads"] as? [[String: Any]])?[port]["kind"] as? String }
            let mouse = move != nil || there == "mouse"
            var b: PadButtons = []
            for n in buttons ?? [] {
                guard let x = mouse ? ["left": PadButtons.mouseLeft, "right": .mouseRight, "middle": .mouseMiddle, "start": .mouseStart][n] : PadButtons(name: n) else {
                    throw SaturnError("“\(n)” isn’t a button: \(mouse ? "left, right, middle, start" : PadButtons.names.filter { !$0.isEmpty }.joined(separator: ", ")).")
                }
                b.insert(x)
            }
            var s: [UInt8] = [128, 128, b.contains(.l) ? 255 : 0, b.contains(.r) ? 255 : 0]
            for (i, v) in (sticks ?? []).prefix(4).enumerated() { s[i] = UInt8(clamping: v) }
            pad = PadState(kind: mouse ? .mouse : sticks != nil || there == "analogue" ? .analogue : .pad, buttons: b, sticks: s, dx: move?.0 ?? 0, dy: move?.1 ?? 0)
        }
        return try machine.advance(seconds: min(max(seconds, 0), 600), input: pad, port: port)
    }

    /// Sets a step going, and waits for it.
    func step(_ a: Args) throws -> [String: Any] {
        _ = try command("step", a)
        let why = try machine.advance(seconds: a["timeout"] as? Double ?? 10, input: nil, port: 0)
        if why == nil {
            _ = try command("cancel_step")
            return try place(["text": "It hasn’t got there yet, and has been left where it is."])
        }
        return try place(why)
    }

    static func passes(_ name: String, _ about: String, _ properties: [String: [String: Any]] = [:], required: [String] = [], command: String? = nil, alone: Bool = false) -> Tool {
        Tool(name: name, about: about, properties: properties, required: required) { t, a in pretty(alone ? try Saturn.command(name, a) : try t.command(command ?? name, a)) }
    }

    static let sticks: [String: Any] = ["type": "array", "items": ["type": "integer"], "description": "For the 3D pad: across and down, 0 to 255 with 128 the middle, then the left and right triggers, from 0"]
    static let cpu = choice("Which processor (the one being followed)", ["master", "slave"])
    static let spaces = choice("Which memory (cpu): what the processors see; or low or high work RAM, VDP1’s memory, the frame buffer being drawn or the one shown, VDP2’s memory, colours, the sound memory, backup memory, the cartridge, the BIOS, the DSP’s program or the cache’s data by itself", ["cpu", "low", "high", "vdp1", "framebuffer", "shown", "vdp2", "cram", "sound", "backup", "cartridge", "bios", "dsp", "cache"])

    // MARK: The tools

    static let tools: [Tool] = [
        passes("status", "What's in the console and what it's doing: BIOS, disc, region, where the program is, time, picture size."),
        Tool(name: "open", about: "Load a disc image (cue, chd, iso, ccd, mds, bin, or zipped) or a program (an ELF, a raw binary for 0x06004000, or SH-2 source, which is assembled, with its labels and lines known to the debugger) and start it.",
             properties: ["path": text("The file"), "restart": flag("Restart the console with it (the default); false swaps a disc while it's running")], required: ["path"]) { t, a in
            pretty(try t.machine.open(a["path"] as? String ?? "", restart: a["restart"] as? Bool ?? true))
        },
        passes("eject_disc", "Open the lid and take the disc out.", ["restart": flag("Restart the console too")]),
        passes("disc", "What the disc says it is: title, maker, serial, regions, tracks."),
        passes("disc_files", "The files on the disc.", ["path": text("A folder on it")]),
        Tool(name: "reset", about: "Press the reset button.") { t, _ in _ = try t.command("reset"); return try t.place(["text": "Reset."]) },
        Tool(name: "power_cycle", about: "Switch the console off and on again.") { t, _ in _ = try t.command("power_cycle"); return try t.place(["text": "Off and on again."]) },
        Tool(name: "run", about: "Let the console run for some emulated seconds. Says so if a breakpoint stops it first.",
             properties: ["seconds": number("How long (1)")]) { t, a in
            try t.place(try t.run((a["seconds"] as? NSNumber)?.doubleValue ?? 1))
        },
        Tool(name: "press", about: "Hold buttons (and sticks) on a controller for a time, let go, then run on for a moment. (A mouse has left, right, middle and start.)",
             properties: ["buttons": buttons, "sticks": sticks, "seconds": number("How long to hold them (0.1)"), "after": number("How long to run on afterwards (0.25)"), "port": number("Controller 1 or 2 (1)")],
             required: []) { t, a in
            let why = try t.run((a["seconds"] as? NSNumber)?.doubleValue ?? 0.1, buttons: a["buttons"] as? [String] ?? [], port: a["port"] as? Int ?? 1, sticks: a["sticks"] as? [Int])
            return try t.place(try why ?? t.run((a["after"] as? NSNumber)?.doubleValue ?? 0.25))
        },
        Tool(name: "play", about: "A sequence of button presses in one go, for menus and combos.",
             properties: ["steps": ["type": "array", "items": ["type": "object", "properties": ["buttons": buttons, "seconds": number("How long (0.1)")]] as [String: Any],
                                    "description": "In order; no buttons is a wait"], "port": number("Controller 1 or 2 (1)")], required: ["steps"]) { t, a in
            for s in a["steps"] as? [[String: Any]] ?? [] {
                if let why = try t.run((s["seconds"] as? NSNumber)?.doubleValue ?? 0.1, buttons: s["buttons"] as? [String] ?? [], port: a["port"] as? Int ?? 1) { return try t.place(why) }
            }
            return try t.place(try t.run(0.1))
        },
        Tool(name: "move_mouse", about: "Move a mouse, plugging it in if it isn't.",
             properties: ["dx": number("To the right"), "dy": number("Downwards"), "buttons": ["type": "array", "items": ["type": "string", "enum": ["left", "right", "middle", "start"]], "description": "Held while it moves"] as [String: Any],
                          "port": number("Port 1 or 2 (1)")], required: ["dx", "dy"]) { t, a in
            let n = { (k: String) in (a[k] as? NSNumber)?.intValue ?? 0 }
            return try t.place(try t.run(0.1, buttons: a["buttons"] as? [String] ?? [], port: a["port"] as? Int ?? 1, move: (n("dx"), n("dy"))))
        },
        Tool(name: "screenshot", about: "The picture on the television now.") { t, _ in
            let p = try t.machine.use { $0.picture() }
            guard let png = p.television?.png else { return errorResult("There’s no picture.") }
            return imageResult(png, "\(p.width) x \(p.height), frame \(p.number)")
        },
        Tool(name: "view_video", about: "Video memory as a picture: a whole background layer, a frame buffer, one of VDP1's sprites, characters (cells) of VDP2's memory, VDP1's memory straight across, or all the colours.",
             properties: ["what": choice("Which", ["layer", "framebuffer", "sprite", "cells", "bitmap", "palette"]), "layer": choice("For layer: which", ["NBG0", "NBG1", "NBG2", "NBG3", "RBG0", "RBG1"]),
                          "drawing": flag("For framebuffer: the one being drawn, not the one shown"), "number": number("For sprite: its number in the sprites tool's list"),
                          "address": address("For cells and bitmap: where in that memory they start (0)."), "colours": number("For cells and bitmap: 16, 256, 2048 or 32768 (16)"), "palette": number("For cells and bitmap: which palette (0)"),
                          "columns": number("For cells: how many across (32)"), "rows": number("For cells: how many down (32)"), "width": number("For bitmap (64)"), "height": number("For bitmap (256)")],
             required: ["what"]) { t, a in
            var a = a
            let what = a["what"] as? String ?? ""
            if let v = a["address"] as? String { a["address"] = ((try t.command("evaluate", ["expression": v]) as? [String: Any])?["value"]) ?? 0 }
            let r = try t.machine.use { s -> (Int, Int, [UInt32]) in
                if let p = s.picture(of: what, a) { return p }
                // (For why not.)
                _ = try s.command("save_picture", a.merging(["path": "/dev/null"]) { $1 })
                throw SaturnError("There’s no picture of that.")
            }
            // Palettes and the like are tiny.
            let n = max(1, min(16, 256 / max(1, r.0)))
            let px = n == 1 ? r.2 : (0..<r.1 * n).flatMap { y in (0..<r.0 * n).map { x in r.2[y / n * r.0 + x / n] } }
            guard let png = CGImage.pixels(px, width: r.0 * n, height: r.1 * n, alpha: true)?.png else { return errorResult("There’s no picture of that.") }
            return imageResult(png, "\(r.0) x \(r.1)" + (n > 1 ? ", \(n) times its size" : ""))
        },
        passes("keep", "Take an instant snapshot of the whole console, under a name.", ["name": text("What to call it")]),
        Tool(name: "restore", about: "Go back to a kept snapshot, exactly.", properties: ["name": text("Which")]) { t, a in
            _ = try t.command("restore", a); return try t.place(["text": "Restored."])
        },
        passes("snapshots", "The snapshots that have been kept."),
        Tool(name: "save_state", about: "Save the console to a file.", properties: ["path": text("Where")], required: ["path"]) { t, a in
            try t.machine.use { $0.saveState() }.write(to: URL(fileURLWithPath: a["path"] as? String ?? ""))
            return textResult("Saved.")
        },
        Tool(name: "load_state", about: "Load a saved console from a file.", properties: ["path": text("Which")], required: ["path"]) { t, a in
            let d = try Data(contentsOf: URL(fileURLWithPath: a["path"] as? String ?? ""))
            try t.machine.use { try $0.loadState(d) }
            return try t.place(["text": "Loaded."])
        },
        passes("set_input", "Hold buttons down until told otherwise (press is easier).",
               ["buttons": buttons, "sticks": sticks, "port": number("1 or 2"), "kind": choice("What's plugged in: analogue is the 3D pad", ["none", "pad", "analogue", "mouse"])], command: "input"),
        passes("options", "How the console behaves, and things to switch off, to see or hear what's left.",
               ["fastBoot": flag("Straight to the game, without the start screen (with MacSaturn's own BIOS)"), "discSpeed": number("Times the real drive's speed, for loading"), "mutedVoices": number("A mask of the 32 sound slots to silence"), "cdMuted": flag("Silence the disc's music"),
                "hiddenLayers": number("A mask of layers not to draw: 1 sprites, 2 RBG0, 4 NBG0, 8 NBG1, 16 NBG2, 32 NBG3, 64 RBG1"), "region": choice("Which console, from when it's next switched on: auto goes by the disc", Saturn.regions),
                "cartridge": choice("What's in the slot: backup memory, or 1 or 4 MB of RAM", Saturn.cartridges)]),
        Tool(name: "pause", about: "Hold the console still (in the app).") { t, _ in try t.machine.setRunning(false); return try t.place(["text": "Paused."]) },
        Tool(name: "continue", about: "Carry on after a breakpoint. In the app it then runs by itself; without a window, for up to `seconds`.",
             properties: ["seconds": number("How long to wait for the next breakpoint (5)")]) { t, a in
            let why = try t.machine.advance(seconds: a["seconds"] as? Double ?? 5, input: nil, port: 0)
            if why == nil { try? t.machine.setRunning(true) }
            return try t.place(why ?? ["text": "Still running: nothing stopped it."])
        },
        Tool(name: "step", about: "Step a processor: into (one instruction, or `count`), over calls, out of the subroutine, by source line, or to the next frame, scanline or interrupt.",
             properties: ["kind": choice("What to step", ["into", "over", "out", "line", "line_over", "frame", "scanline", "interrupt"]),
                          "count": number("How many (1)"), "line": number("The scanline to stop at"), "cpu": cpu]) { t, a in try t.step(a) },
        Tool(name: "run_to", about: "Run until the program reaches an address.",
             properties: ["address": address("Where to stop."), "timeout": number("Emulated seconds to wait (10)"), "cpu": cpu], required: ["address"]) { t, a in
            var a = a; a["kind"] = "to"; return try t.step(a)
        },
        Tool(name: "follow", about: "Choose the processor that steps, registers and the call stack are about.", properties: ["cpu": cpu], required: ["cpu"]) { t, a in
            _ = try t.command("follow", a); return try t.place(nil)
        },
        Tool(name: "step_back", about: "Undo instructions: the console goes back in time.", properties: ["count": number("How many (1)")]) { t, a in
            _ = try t.command("back", a); return try t.place(nil)
        },
        Tool(name: "reverse_continue", about: "Run backwards to the last time a breakpoint or watchpoint would have stopped it: who wrote this value?") { t, _ in
            let r = try t.command("reverse_continue") as? [String: Any]
            return try t.place(r?["reason"] as? [String: Any])
        },
        Tool(name: "rewind", about: "Go back some seconds (up to about a minute).", properties: ["seconds": number("How far (1)")]) { t, a in
            _ = try t.command("rewind", a); return try t.place(nil)
        },
        Tool(name: "registers", about: "A processor's registers, and the sound 68000's.", properties: ["cpu": cpu]) { t, a in
            let r = try t.command("registers", a) as? [String: Any] ?? [:]
            func rows(_ l: Any?) -> [String] {
                let l = l as? [[String: Any]] ?? []
                return stride(from: 0, to: l.count, by: 8).map { i in
                    l[i..<min(i + 8, l.count)].map { "\($0["name"] ?? "")=" + String(format: "0x%0\(($0["bits"] as? Int ?? 32) / 4)X", ($0["value"] as? Int) ?? 0) }.joined(separator: " ")
                }
            }
            var lines = ["\(r["cpu"] ?? ""): flags=\(r["flags"] ?? "") mask=\(r["mask"] ?? 0)"] + rows(r["main"])
            if r["sleeping"] as? Bool == true { lines.append("(It's waiting for an interrupt.)") }
            if r["slaveOn"] as? Bool != true { lines.append("(The second processor's off.)") }
            lines += ["sound 68000: flags=\(r["soundFlags"] ?? "")" + (r["soundOn"] as? Bool == true ? "" : " (off)")] + rows(r["sound"])
            return textResult(lines.joined(separator: "\n"))
        },
        passes("set_register", "Change a register.", ["name": text("Such as r4, pc, pr, sr or t"), "value": address("Its new value."), "cpu": cpu], required: ["name", "value"]),
        Tool(name: "read_memory", about: "Memory, as hex and text.", properties: ["address": address("Where."), "length": number("How many bytes (128)"), "space": spaces], required: ["address"]) { t, a in
            var a = a; a["length"] = min((a["length"] as? NSNumber)?.intValue ?? 128, 16384)
            let r = try t.command("peek", a) as? [String: Any] ?? [:]
            let at = UInt32(truncatingIfNeeded: (r["address"] as? NSNumber)?.int64Value ?? 0)
            let b = Array((r["hex"] as? String ?? "").utf8)
            let bytes = stride(from: 0, to: b.count, by: 2).compactMap { UInt8(String(decoding: b[$0..<$0 + 2], as: UTF8.self), radix: 16) }
            return textResult(stride(from: 0, to: bytes.count, by: 16).map { i in
                let row = bytes[i..<min(i + 16, bytes.count)]
                let h = row.map { String(format: "%02X", $0) }.joined(separator: " ").padding(toLength: 47, withPad: " ", startingAt: 0)
                return String(format: "%08X  ", at &+ UInt32(i)) + h + "  " + String(row.map { (32..<127).contains($0) ? Character(UnicodeScalar($0)) : "." })
            }.joined(separator: "\n"))
        },
        passes("write_memory", "Change memory: hex bytes, text, or a value of a size.",
               ["address": address("Where."), "hex": text("Bytes, such as \"0A 00\""), "text": text("Text"), "value": address("A number."), "size": number("Its size, 1 to 4 bytes: otherwise, as many as it needs"), "space": spaces],
               required: ["address"], command: "poke"),
        passes("search_memory", "Find bytes, text or a value in work RAM, sound RAM or video memory. Give an earlier search's addresses as `within` to narrow it down as the value changes.",
               ["hex": text("Bytes"), "text": text("Text"), "value": address("A number."), "size": number("1 to 4 bytes: otherwise, as many as it needs"),
                "within": ["type": "array", "items": ["type": "integer"], "description": "Addresses to look at again"], "max": number("How many to list (100)")], command: "search"),
        Tool(name: "disassemble", about: "The code at an address (or where the program is).",
             properties: ["address": address("Where (PC)."), "count": number("Instructions (24)"), "before": number("Instructions before it to show too"), "cpu": choice("Whose code: the sound 68000's and the SCU's DSP too", ["master", "slave", "sound", "dsp"])]) { t, a in
            var a = a; if a["count"] == nil { a["count"] = 24 }
            let l = try t.command("disassemble", a) as? [[String: Any]] ?? []
            return textResult(l.map { d in
                let head = (d["symbol"] as? String).map { "\($0):\n" } ?? ""
                let mark = d["current"] as? Bool == true ? "→" : d["breakpoint"] != nil ? "●" : " "
                let note = (d["note"] as? String).map { "   ; \($0)" } ?? ""
                return "\(head)\(mark) \(hex(d["address"]).dropFirst(2))  \((d["hex"] as? String ?? "").padding(toLength: 10, withPad: " ", startingAt: 0))  \(d["text"] ?? "")\(note)"
            }.joined(separator: "\n"))
        },
        passes("assemble", "Assemble SH-2 code at an address, and write it there with write. Delay slots aren't filled for you.",
               ["address": address("Where it goes."), "source": text("One instruction, label or directive to a line"), "write": flag("Put it in memory")], required: ["address", "source"]),
        passes("add_breakpoint", "Stop when code runs (execute), memory or a hardware register is read or written, by a processor or DMA (read, write, access), an interrupt is taken, a line of the picture is reached (scanline), or the program goes wrong (crash: an illegal instruction or an address error).",
               ["kind": choice("What sort (execute)", ["execute", "read", "write", "access", "interrupt", "scanline", "crash"]),
                "address": address("Where; for scanline, the line."), "length": number("Bytes to watch (1)"),
                "source": choice("For interrupt", ["any", "vblank-in", "vblank-out", "hblank-in", "timer0", "timer1", "dsp", "sound", "smpc", "pad", "dma0", "dma1", "dma2", "dma-illegal", "drawn", "cd"]), "file": text("Or a source file…"), "line": number("…and line"),
                "condition": text("Only when this is true, such as r0 == 5 && w[r4 + 2] > 100"), "log": text("Don't stop: log this, with {expressions}"),
                "ignore": number("Let it pass this many times first"), "cpu": choice("Only for this processor (either)", ["master", "slave"])]),
        passes("breakpoints", "The breakpoints, and how often each has been met."),
        passes("update_breakpoint", "Change a breakpoint.", ["id": number("Which"), "enabled": flag("On or off"), "condition": text("A condition"), "log": text("Text to log"), "ignore": number("Times to ignore")], required: ["id"]),
        passes("delete_breakpoint", "Delete a breakpoint, or all of them.", ["id": number("Which"), "all": flag("All of them")]),
        passes("call_stack", "Who called whom to get here."),
        passes("evaluate", "Work out an expression: registers, symbols, b[…], w[…] and l[…] for memory, and C's operators.", ["expression": text("Such as w[r4 + 2] & 0xFF")], required: ["expression"]),
        passes("hardware", "The hardware's state: the picture and its layers, VDP1, the SCU with its DMA, timers, interrupts and DSP, both processors' timers and DMA, all 32 sound slots, the CD drive, and controllers."),
        passes("sprites", "VDP1's list of things to draw, in order: sprites, polygons, lines and settings, with their corners and colours.", ["max": number("How many (512)")]),
        passes("trace", "Record every instruction. Turn it on, run, then read the last of them with the values they made.", ["on": flag("Start or stop"), "count": number("How many to list (100)")]),
        passes("profile", "Find where the time goes, by function. Turn it on, run, then read it.", ["on": flag("Start or stop"), "clear": flag("Start again from nothing"), "max": number("How many functions (40)")]),
        passes("debug_log", "What log points have written.", ["since": number("Only lines after this number")], command: "log"),
        passes("load_symbols", "Names for addresses, from an ELF file, a linker's .map, or lines of \"address name\". ELFs with debug information have source lines too.",
               ["path": text("The file"), "replace": flag("Forget the others")], required: ["path"]),
        passes("find_symbols", "Look symbols up by name.", ["text": text("Part of the name"), "max": number("How many (100)")]),
        passes("add_symbol", "Name an address.", ["name": text("Its name"), "address": address("Where.")], required: ["name", "address"]),
        passes("backup_memory", "The saved games in backup memory.", ["slot": number("1 is the console's own, 2 a cartridge's (1)")], command: "card"),
        passes("delete_save", "Delete a saved game.", ["slot": number("1 or 2 (1)"), "name": text("Which")], required: ["name"]),
        passes("export_save", "Write one saved game to a file, in the usual .bup form.", ["slot": number("1 or 2 (1)"), "name": text("Which"), "path": text("Where")], required: ["name", "path"]),
        passes("import_save", "Put a saved game (.bup) in backup memory.", ["slot": number("1 or 2 (1)"), "path": text("Which")], required: ["path"]),
        passes("build", "Assemble a program's source to a raw binary, or to a disc image that starts it if 'to' ends in .iso, without running it.", ["path": text("The source"), "to": text("Where it goes")], required: ["path", "to"], alone: true),
    ]
}
