import SaturnKit
import CGtk
import Foundation

/// Everything inside: the picture and what it's made of, the sound, the
/// drive, and what's being copied.
@MainActor
enum ChipsWindow {
    enum Tab: String, CaseIterable { case picture = "Picture", sound = "Sound", control = "Interrupts & DMA", drive = "Drive & the Rest" }
    private static var m: Machine { .shared }
    private static var d: DebuggerModel { m.debugger }

    static func make() -> Window { make(.picture) }
    static func make(_ tab: Tab) -> Window {
        let tabs = Tabs([(Tab.picture.rawValue, pictureTab()), (Tab.sound.rawValue, soundTab()), (Tab.control.rawValue, controlTab()), (Tab.drive.rawValue, driveTab())], selected: Tab.allCases.firstIndex(of: tab)!)
        let title = WindowTitle("Hardware")
        let w = toolWindow("Hardware", 1080, 740, header: HeaderBar(title: title).start(tabs.group), tabs.stack)
        w.minimumSize(width: 820, height: 500)
        w.track { title.subtitle = m.isOn ? m.paused ? "Paused" : "Running" : "The console’s off"; tabs.stack.isEnabled = m.isOn }
        // (A new console's asked at once.)
        w.track { _ = m.consoles; MainLoop.after(0) { d.refresh() } }
        d.watchers += 1
        d.wantsHardware += 1
        d.refresh()
        w.onDestroy { d.watchers -= 1; d.wantsHardware -= 1 }
        return w
    }

    /// The hardware, whenever there's more of it.
    private static func follow(_ w: Widget, _ show: @escaping @MainActor (JSON) -> Void) { w.track { _ = d.hardwareNumber; show(d.hardware) } }
    private static func page(_ w: Widget) -> Widget { ScrolledWindow(w.margin(20)) }
    /// Facts, side by side in columns.
    private static func columns(_ all: [(JSON) -> [Facts?]]) -> Widget {
        let views = all.map { _ in FactsView() }, b = Box(.horizontal, spacing: 36) { views.map { $0.box.align(vertical: GTK_ALIGN_START) } }.homogeneous()
        follow(b) { h in for (v, f) in zip(views, all) { v.show(f(h)) } }
        return page(b)
    }

    /// The debugger's, at its side.
    static func little() -> Widget {
        let a = FactsView(), b = FactsView()
        let box = Box(.vertical, spacing: 16) {
            Button("All the Hardware…").action("app.hardware").align(horizontal: GTK_ALIGN_START)
            a.box
            Box(.vertical, spacing: 5) { Label("Sound", style: "heading").xalign(0); voices(compact: true) }
            b.box
        }
        follow(box) { a.show([picture($0)]); b.show([interrupts($0)]) }
        box.onMap { d.wantsHardware += 1; d.refresh() }
        box.onUnmap { d.wantsHardware -= 1 }
        return ScrolledWindow(box.margin(14), horizontal: GTK_POLICY_NEVER)
    }

    // MARK: Facts

    private static func part(_ h: JSON, _ k: String) -> JSON { h[k] as? JSON ?? [:] }
    private static func names(_ v: Any?) -> String { let l = v as? [String] ?? []; return l.isEmpty ? "none" : l.joined(separator: ", ") }
    private static func yes(_ v: Any?) -> Bool { v as? Bool ?? false }
    private static func number(_ d: JSON, _ k: String) -> Int { d[k] as? Int ?? 0 }
    private static func list(_ v: Any?) -> String { (v as? [Int] ?? []).map(String.init).joined(separator: ", ") }
    private static func hz(_ v: Any?) -> Double { (v as? NSNumber)?.doubleValue ?? 0 }

    private static func picture(_ h: JSON) -> Facts {
        let p = part(h, "picture")
        return Facts("The Picture", [
            ("Size", "\(number(p, "width")) × \(number(p, "height"))\(yes(p["double"]) ? ", twice the lines" : yes(p["interlaced"]) ? ", interlaced" : "")"),
            ("Line", "\(number(p, "line")) of \(number(p, "lines"))\(yes(p["vblank"]) ? ", between pictures" : "")"),
            ("Frame", "\(number(p, "frame"))"),
            ("Display", yes(p["display"]) ? "on" : "off"),
            ("Television", "\(yes(p["pal"]) ? "PAL" : "NTSC"), \(String(format: "%.2f", hz(p["refresh"]))) Hz"),
            ("Colours", p["colourMode"] as? String ?? ""),
        ])
    }
    private static func sprites(_ h: JSON) -> [Facts?] {
        let s = part(h, "sprites")
        return [Facts("VDP1, for Sprites", [
            ("Now", yes(s["drawing"]) ? "drawing, at 0x\(String(number(s, "at"), radix: 16, uppercase: true))" : "finished"),
            ("Last list", "\(number(s, "commands")) commands, \(number(s, "pixels").formatted()) dots"),
            ("Drawing in", "frame buffer \(number(s, "buffer") + 1)\(yes(s["wide"]) ? ", a byte to a dot" : "")"),
            ("Clipped to", list(s["system"])),
            ("Or by the program", list(s["user"])),
            ("From", list(s["local"])),
        ]), Facts("Its Registers", (s["registers"] as? [JSON] ?? []).map { ($0["name"] as? String ?? "", String(format: "%04X", number($0, "value"))) })]
    }
    private static func interrupts(_ h: JSON) -> Facts {
        Facts("Interrupts", (part(h, "scu")["interrupts"] as? [JSON] ?? []).map { i in
            (i["name"] as? String ?? "", (yes(i["masked"]) ? "off" : "on, level \(number(i, "level"))") + (yes(i["waiting"]) ? ", waiting" : ""))
        })
    }
    private static func copy(_ x: JSON, running: Bool) -> String { "\(hexa(u32(x["from"]))) → \(hexa(u32(x["to"]))), \(number(x, "count").formatted())\(running ? ", running" : "")" }
    private static func scu(_ h: JSON) -> [Facts?] {
        let s = part(h, "scu"), t = part(s, "timers"), p = part(s, "dsp")
        return [Facts("The SCU’s DMA", (s["dma"] as? [JSON] ?? []).enumerated().flatMap { i, x in
                    [("Level \(i)", copy(x, running: yes(x["running"]))), ("Starts", yes(x["on"]) ? "\(x["start"] as? String ?? "")\(yes(x["list"]) ? ", from a list" : "")" : "never: it’s off")]
                }),
                Facts("Its Timers", [("Timer 0", yes(t["on"]) ? "at line \(number(t, "line"))" : "off"), ("Timer 1", yes(t["on"]) ? "\(number(t, "dot")) into it" : "off")]),
                Facts("Its DSP", [("Now", yes(p["running"]) ? "running, at \(String(format: "%02X", number(p, "pc")))" : "stopped"), ("A, P", "\(p["a"] ?? 0), \(p["p"] ?? 0)"), ("Instructions run", number(p, "steps").formatted())])]
    }
    private static func processor(_ title: String, _ c: JSON) -> Facts {
        let t = part(c, "timer"), k = part(c, "cache"), w = part(c, "watchdog"), d = part(c, "divider")
        return Facts(title, [
            ("Now", yes(c["on"]) ? (yes(c["sleeping"]) ? "waiting for an interrupt" : "running") + ", at " + hexa(u32(c["pc"])) : "off"),
            ("Cache", yes(k["on"]) ? yes(k["twoWay"]) ? "on, half of it as RAM" : "on" : "off"),
            ("Timer", "\(number(t, "count")), to \(number(t, "a")) and \(number(t, "b"))"),
            ("Watchdog", "\(number(w, "count"))"),
            ("Divided", "\(number(d, "answer")), \(number(d, "left")) left"),
        ] + (c["dma"] as? [JSON] ?? []).enumerated().map { i, x in ("DMA \(i)", copy(x, running: yes(x["on"]) && !yes(x["done"]))) })
    }
    private static func drive(_ h: JSON) -> Facts {
        let d = part(h, "drive"), parts = (d["partitions"] as? [Int] ?? []).enumerated().filter { $0.element > 0 }.map { "\($0.offset): \($0.element)" }
        return Facts("The CD Drive", [
            ("Now", d["status"] as? String ?? ""),
            ("At", "\(d["time"] as? String ?? ""), sector \(number(d, "sector"))"),
            ("Read", "\(number(d, "sectors").formatted()) sectors"),
            ("Last asked", d["command"] as? String ?? ""),
            ("Commands", number(d, "commands").formatted()),
            ("Buffer", "\(number(d, "free")) of 200 sectors free"),
            ("Kept in partitions", parts.isEmpty ? "none" : parts.joined(separator: ", ")),
            ("Flags", names(d["hirq"])),
            ("Speed", "\(number(d, "speed"))× the real one’s"),
        ])
    }
    private static func rest(_ h: JSON) -> [Facts?] {
        let m = part(h, "smpc"), t = m["clock"] as? [Int] ?? [], c = part(h, "cartridge")
        return [Facts("SMPC", [("Clock", t.count == 7 ? String(format: "%d-%02d-%02d, %02d:%02d:%02d", t[0], t[1], t[2], t[4], t[5], t[6]) : ""), ("Processors", String(format: "%.2f MHz", hz(m["hz"]) / 1_000_000)), ("Controllers read", number(m, "polls").formatted())]),
                Facts("Controllers", (h["pads"] as? [JSON] ?? []).enumerated().map { n, p in
                    let kind = p["kind"] as? String ?? ""
                    return ("Port \(n + 1), \(["pad": "control pad", "analogue": "3D pad", "none": "nothing"][kind] ?? "mouse")", names(p["buttons"]) + (kind == "analogue" ? "; " + list(p["sticks"]) : ""))
                }),
                Facts("The Slot at the Back", [("Has", ["none": "nothing", "backup": "backup memory", "ram1": "1 MB of RAM", "ram4": "4 MB of RAM"][c["kind"] as? String ?? ""] ?? "")])]
    }

    private static func controlTab() -> Widget { columns([{ [interrupts($0)] }, scu, { [processor("The Master SH-2", part($0, "master")), processor("The Slave SH-2", part($0, "slave"))] }]) }
    private static func driveTab() -> Widget { columns([{ [drive($0)] }, rest]) }

    // MARK: The picture

    /// The picture, and the layers it's put together from.
    private static func pictureTab() -> Widget {
        let shot = DotView(), facts = FactsView()
        shot.area.expand().style("screen")
        let left = Box(.vertical) { shot.area; layerTable().margin(12) }
        let split = Paned(.horizontal, start: left, end: ScrolledWindow(facts.box.margin(14), horizontal: GTK_POLICY_NEVER).size(width: 320), position: 740).resizes(start: true, end: false)
        follow(split) { facts.show([picture($0)] + sprites($0)) }
        poll(split, { 120 }, { { $0.picture() } }) { p in
            // (Any size fills the same television.)
            shot.shape = Picture.aspect * Double(p.height) / Double(p.width)
            shot.show(p.image)
        }
        return split
    }

    static let layerNames = ["Sprites", "RBG0", "NBG0", "NBG1", "NBG2", "NBG3", "RBG1"]
    /// The seven layers, each to take away and put back.
    private static func layerTable() -> Widget {
        let g = Grid(rowSpacing: 3, columnSpacing: 16)
        let rows = layerNames.enumerated().map { i, n in
            let t = CheckButton(n) { if $0 != (m.hiddenLayers >> i & 1 == 0) { m.hide(layers: m.hiddenLayers ^ 1 << i) } }, p = Label("", style: "dim-label").xalign(0), a = Label("", style: "dim-label").xalign(0).ellipsize().expand(horizontal: true)
            t.track { t.isOn = m.hiddenLayers >> i & 1 == 0 }
            g.attach(t, column: 0, row: Int32(i)).attach(p, column: 1, row: Int32(i)).attach(a, column: 2, row: Int32(i))
            return (t, p, a)
        }
        follow(g) { h in
            for (i, (l, r)) in zip(h["layers"] as? [JSON] ?? [], rows).enumerated() {
                let on = yes(l["on"])
                r.0.isEnabled = on
                r.1.text = on ? i == 0 ? "" : "priority \(number(l, "priority"))" : "off"
                r.2.text = l["about"] as? String ?? ""
            }
        }
        return g
    }
    /// The same, as small buttons.
    static func layers() -> Widget {
        let g = Grid(rowSpacing: 5, columnSpacing: 5)
        for (i, n) in layerNames.enumerated() {
            let l = Label(n, style: "caption-heading").align(horizontal: GTK_ALIGN_CENTER), b = Button(child: l) { m.hide(layers: m.hiddenLayers ^ 1 << i) }.expand(horizontal: true)
            b.track { let off = m.hiddenLayers >> i & 1 == 1; l.setStyle("off", off); b.tooltip(off ? "Draw \(n) again" : "Don’t draw \(n)") }
            g.attach(b, column: Int32(i % 4), row: Int32(i / 4))
        }
        return Box(.vertical, spacing: 5) { Label("Layers", style: "heading").xalign(0); g }
    }

    // MARK: The sound

    /// The 32 slots, to look at and to silence.
    private static func voices(compact: Bool) -> Widget {
        let g = Grid(rowSpacing: 4, columnSpacing: compact ? 2 : 4)
        gtk_grid_set_column_homogeneous(cast(g.widget), 1)
        var now: [(level: Double, muted: Bool)] = Array(repeating: (0, false), count: 32), kinds = Array(repeating: "", count: 32)
        let bars = (0..<32).map { n in
            let area = DrawingArea(width: compact ? 10 : 20, height: compact ? 26 : 110) { c, w, h in
                c.color(0.5, 0.5, 0.5, 0.2); c.roundedRectangle(0, 0, w, h, radius: 3); c.fill()
                let up = h * now[n].level
                if up > 0 { if now[n].muted { c.color(0.5, 0.5, 0.5) } else { c.paint(Look.buttons[n % 3]) }; c.roundedRectangle(0, h - up, w, up, radius: min(3, up / 2)); c.fill() }
            }
            let label = Label("\(n + 1)", style: compact ? "slot-little" : "slot")
            let b = Button(child: Box(.vertical, spacing: 2) { area; label }) { m.mute(voices: m.mutedVoices ^ 1 << n) }.style("flat", "slot-button").expand(horizontal: true)
            let across = compact ? 16 : 32
            g.attach(b, column: Int32(n % across), row: Int32(n / across))
            return (area, label, b)
        }
        follow(g) { h in
            for (n, v) in (part(h, "sound")["voices"] as? [JSON] ?? []).prefix(32).enumerated() {
                let new = (min(1, max(0, Double(number(v, "level")) / 1023)), yes(v["muted"])), kind = v["kind"] as? String ?? ""
                if new.1 != now[n].muted || kind != kinds[n] {
                    bars[n].1.setStyle("off", new.1)
                    bars[n].2.tooltip("Slot \(n + 1): \(kind)").accessibleLabel("Slot \(n + 1)\(new.1 ? ", silenced" : "")")
                    kinds[n] = kind
                }
                if new != now[n] { now[n] = new; bars[n].0.queueDraw() }
            }
        }
        return Box(.vertical, spacing: 6) {
            Label(compact ? "Click a slot to silence it." : "Each of the 32 slots plays a sample or noise, and can bend the pitch of others. Click one to silence it.", style: "caption", "dim-label").xalign(0).wrap()
            g
        }
    }

    private static func soundTab() -> Widget {
        let table = WordTable(), facts = FactsView(), nothing = Label("Nothing’s playing", style: "dim-label").xalign(0)
        var all = false
        let cd = CheckButton("Silence the disc’s music") { if $0 != m.cdMuted { m.mute(cd: $0) } }
        cd.track { cd.isOn = m.cdMuted }
        let quiet = CheckButton("Show the quiet ones") { all = $0; show(d.hardware) }
        func show(_ h: JSON) {
            let s = part(h, "sound")
            let shown = (s["voices"] as? [JSON] ?? []).enumerated().filter { all || $0.element["phase"] as? String != "off" }
            table.show([["Slot", "Playing", "Now", "Pitch", "Left, right", "At", "Loops", "Bent by", "Effect"]] + shown.map { n, v in
                let bend = part(v, "bend"), from = bend["from"] as? [Int] ?? [0, 0], e = part(v, "effect")
                return ["\(n + 1)", v["kind"] as? String ?? "", v["phase"] as? String ?? "", "\(Int(hz(v["hz"])).formatted()) a second", list(v["volume"]), String(format: "%05X", number(v, "address")), v["loop"] as? String ?? "",
                        number(bend, "level") < 5 ? "–" : "\(from[0] + 1), \(from[1] + 1)", number(e, "send") == 0 ? "–" : "\(number(e, "send")) to \(number(e, "to"))"]
            })
            nothing.isVisible = shown.isEmpty
            facts.show([Facts("All Together", [
                ("Volume", "\(number(s, "volume")) of 15"),
                ("The 68000", yes(s["running"]) ? "running, at \(String(number(s, "pc"), radix: 16, uppercase: true))" : "off"),
                ("Effects out", list(Array((s["effects"] as? [Int] ?? []).prefix(4)))),
                ("The disc’s sound", list(s["stereo"])),
            ])])
        }
        let b = Box(.vertical, spacing: 18) {
            voices(compact: false)
            Box(.horizontal, spacing: 16) { cd; Button("Silence All") { m.mute(voices: 0xFFFF_FFFF) }; Button("Play All") { m.mute(voices: 0) }; Spacer(); quiet }.expand(horizontal: true, vertical: false)
            Box(.horizontal, spacing: 36) { Box(.vertical, spacing: 5) { table.grid; nothing }.expand(horizontal: true); facts.box.size(width: 230).align(vertical: GTK_ALIGN_START) }
        }
        follow(b, show)
        return page(b)
    }
}
