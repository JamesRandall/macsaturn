import SaturnKit
import SwiftUI

/// Everything inside: the picture and what it's made of, the sound, the
/// drive, and what's being copied.
struct ChipsWindow: View {
    enum Tab: String, CaseIterable, Identifiable { case picture = "Picture", sound = "Sound", control = "Interrupts & DMA", drive = "Drive & the Rest"; var id: Self { self } }
    @State private var machine = Machine.shared
    @State private var tab: Tab
    init(tab: Tab = .picture) { _tab = State(initialValue: tab) }
    private var d: DebuggerModel { machine.debugger }

    var body: some View {
        let _ = d.hardwareNumber
        Group {
            switch tab {
            case .picture: PictureView(h: d.hardware)
            case .sound: SoundView(h: d.hardware)
            case .control: ControlView(h: d.hardware)
            case .drive: DriveView(h: d.hardware)
            }
        }
        .frame(minWidth: 820, maxWidth: .infinity, minHeight: 500, maxHeight: .infinity)
        .navigationTitle("Hardware")
        .navigationSubtitle(machine.isOn ? machine.paused ? "Paused" : "Running" : "The console’s off")
        .toolbar { ToolbarItem(placement: .principal) { Picker("Show", selection: $tab) { ForEach(Tab.allCases) { Text($0.rawValue).tag($0) } }.pickerStyle(.segmented) } }
        .onAppear { d.watchers += 1; d.wantsHardware += 1; d.refresh() }
        .onDisappear { d.watchers -= 1; d.wantsHardware -= 1 }
        .disabled(!machine.isOn)
    }
}

/// Asks for something again and again, while it's looked at.
struct Polling<T: Sendable>: ViewModifier {
    let every: Duration
    let ask: @Sendable (Saturn) throws -> T
    let take: (T) -> Void
    func body(content: Content) -> some View {
        content.task(id: Machine.shared.consoles) {
            while !Task.isCancelled {
                if let v = try? await Machine.shared.host?.answer(ask), !Task.isCancelled { take(v) }
                try? await Task.sleep(for: every)
            }
        }
    }
}
extension View {
    func polling<T: Sendable>(_ every: Duration, _ ask: @escaping @Sendable (Saturn) throws -> T, _ take: @escaping (T) -> Void) -> some View { modifier(Polling(every: every, ask: ask, take: take)) }
}

private func part(_ h: JSON, _ k: String) -> JSON { h[k] as? JSON ?? [:] }
private func names(_ v: Any?) -> String { let l = v as? [String] ?? []; return l.isEmpty ? "none" : l.joined(separator: ", ") }
private func yes(_ v: Any?) -> Bool { v as? Bool ?? false }
private func number(_ d: JSON, _ k: String) -> Int { d[k] as? Int ?? 0 }

/// The picture, and the layers it's put together from.
private struct PictureView: View {
    let h: JSON
    struct Shot: Sendable { var image: CGImage? }
    @State private var shot: Shot?
    var body: some View {
        HSplitView {
            VStack(spacing: 0) {
                ZStack { if let i = shot?.image { Image(decorative: i, scale: 1).resizable().interpolation(.none) } else { Color.black } }
                    .aspectRatio(4 / 3, contentMode: .fit).frame(maxWidth: .infinity, maxHeight: .infinity).background(.black)
                LayerTable(h: h).padding(12)
            }.frame(minWidth: 480, maxWidth: .infinity)
            ScrollView {
                VStack(alignment: .leading, spacing: 18) {
                    PictureRows(h: h)
                    SpriteRows(h: h)
                }.padding(14)
            }.frame(minWidth: 290, idealWidth: 320, maxWidth: 400)
        }
        .polling(.milliseconds(120), { Shot(image: $0.picture().image) }, { shot = $0 })
    }
}

/// The seven layers, each to take away and put back.
private struct LayerTable: View {
    let h: JSON
    @State private var machine = Machine.shared
    var body: some View {
        Grid(alignment: .leading, horizontalSpacing: 14, verticalSpacing: 5) {
            ForEach(Array((h["layers"] as? [JSON] ?? []).enumerated()), id: \.offset) { i, l in
                let on = yes(l["on"]), shown = machine.hiddenLayers >> i & 1 == 0
                GridRow {
                    Toggle(l["name"] as? String ?? "", isOn: Binding(get: { shown }, set: { _ in machine.hide(layers: machine.hiddenLayers ^ 1 << i) })).disabled(!on)
                    Text(on ? i == 0 ? "" : "priority \(number(l, "priority"))" : "off").foregroundStyle(.secondary)
                    Text(l["about"] as? String ?? "").lineLimit(1).foregroundStyle(.secondary)
                }.font(.callout)
            }
        }.frame(maxWidth: .infinity, alignment: .leading)
    }
}

/// The same, as small buttons.
struct LayerSwitches: View {
    @State private var machine = Machine.shared
    var body: some View {
        ChipGroup("Layers") {
            LazyVGrid(columns: [GridItem(.adaptive(minimum: 62), spacing: 5)], alignment: .leading, spacing: 5) {
                ForEach(Array(["Sprites", "RBG0", "NBG0", "NBG1", "NBG2", "NBG3", "RBG1"].enumerated()), id: \.offset) { i, n in
                    let off = machine.hiddenLayers >> i & 1 == 1
                    Button { machine.hide(layers: machine.hiddenLayers ^ 1 << i) } label: { Text(n).font(.caption.bold()).strikethrough(off).foregroundStyle(off ? .red : .primary).frame(maxWidth: .infinity).padding(.vertical, 4).background(.quaternary, in: RoundedRectangle(cornerRadius: 5)) }
                        .buttonStyle(.plain).help(off ? "Draw \(n) again" : "Don’t draw \(n)")
                }
            }
        }
    }
}

struct PictureRows: View {
    let h: JSON
    var body: some View {
        let p = part(h, "picture")
        ChipGroup("The Picture") {
            ChipRow("Size", "\(number(p, "width")) × \(number(p, "height"))\(yes(p["double"]) ? ", twice the lines" : yes(p["interlaced"]) ? ", interlaced" : "")")
            ChipRow("Line", "\(number(p, "line")) of \(number(p, "lines"))\(yes(p["vblank"]) ? ", between pictures" : "")")
            ChipRow("Frame", "\(number(p, "frame"))")
            ChipRow("Display", yes(p["display"]) ? "on" : "off")
            ChipRow("Television", "\(yes(p["pal"]) ? "PAL" : "NTSC"), \((p["refresh"] as? Double ?? 0).formatted(.number.precision(.fractionLength(2)))) Hz")
            ChipRow("Colours", p["colourMode"] as? String ?? "")
        }
    }
}

private struct SpriteRows: View {
    let h: JSON
    var body: some View {
        let s = part(h, "sprites"), box = { (k: String) in (s[k] as? [Int] ?? []).map(String.init).joined(separator: ", ") }
        ChipGroup("VDP1, for Sprites") {
            ChipRow("Now", yes(s["drawing"]) ? "drawing, at 0x\(String(number(s, "at"), radix: 16, uppercase: true))" : "finished")
            ChipRow("Last list", "\(number(s, "commands")) commands, \(number(s, "pixels").formatted()) dots")
            ChipRow("Drawing in", "frame buffer \(number(s, "buffer") + 1)\(yes(s["wide"]) ? ", a byte to a dot" : "")")
            ChipRow("Clipped to", box("system"))
            ChipRow("Or by the program", box("user"))
            ChipRow("From", box("local"))
        }
        ChipGroup("Its Registers") {
            ForEach(Array((s["registers"] as? [JSON] ?? []).enumerated()), id: \.offset) { _, r in ChipRow(r["name"] as? String ?? "", String(format: "%04X", number(r, "value"))) }
        }
    }
}

struct InterruptRows: View {
    let h: JSON
    var body: some View {
        ChipGroup("Interrupts") {
            ForEach(Array((part(h, "scu")["interrupts"] as? [JSON] ?? []).enumerated()), id: \.offset) { _, i in
                ChipRow(i["name"] as? String ?? "", (yes(i["masked"]) ? "off" : "on, level \(number(i, "level"))") + (yes(i["waiting"]) ? ", waiting" : ""))
            }
        }
    }
}

/// The 32 slots, to look at and to silence.
struct VoicesView: View {
    let h: JSON
    var compact = false
    var body: some View {
        let l = part(h, "sound")["voices"] as? [JSON] ?? []
        Text(compact ? "Click a slot to silence it." : "Each of the 32 slots plays a sample or noise, and can bend the pitch of others. Click one to silence it.").font(.caption).foregroundStyle(.secondary)
        LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: compact ? 3 : 7), count: compact ? 16 : 32), spacing: 6) {
            ForEach(Array(l.enumerated()), id: \.offset) { n, v in
                let muted = yes(v["muted"]), level = Double(number(v, "level")) / 1023, tall = compact ? 26.0 : 110
                Button { Machine.shared.mute(voices: l.enumerated().reduce(0) { $0 | (yes($1.element["muted"]) ? 1 << $1.offset : 0) } ^ 1 << n) } label: {
                    VStack(spacing: 3) {
                        ZStack(alignment: .bottom) {
                            RoundedRectangle(cornerRadius: 3).fill(.quaternary)
                            RoundedRectangle(cornerRadius: 3).fill(muted ? Color.gray : Theme.buttons[n % 3]).frame(height: tall * min(1, max(0, level)))
                        }.frame(height: tall)
                        Text("\(n + 1)").font(.system(size: compact ? 8 : 10, weight: .bold)).lineLimit(1).strikethrough(muted).foregroundStyle(muted ? .red : .primary)
                    }.contentShape(Rectangle())
                }.buttonStyle(.plain).help("Slot \(n + 1): \(v["kind"] as? String ?? "")").accessibilityLabel("Slot \(n + 1)\(muted ? ", silenced" : "")")
            }
        }
    }
}

private struct SoundView: View {
    let h: JSON
    @State private var machine = Machine.shared
    @State private var all = false
    struct Voice: Identifiable { var id: Int, d: JSON }
    var body: some View {
        let s = part(h, "sound"), voices = (s["voices"] as? [JSON] ?? []).enumerated().map { Voice(id: $0, d: $1) }
        let shown = voices.filter { all || $0.d["phase"] as? String != "off" }
        ScrollView {
            VStack(alignment: .leading, spacing: 18) {
                VoicesView(h: h)
                HStack(spacing: 20) {
                    Toggle("Silence the disc’s music", isOn: Binding(get: { machine.cdMuted }, set: { machine.mute(cd: $0) }))
                    Button("Silence All") { machine.mute(voices: 0xFFFF_FFFF) }
                    Button("Play All") { machine.mute(voices: 0) }
                    Spacer()
                    Toggle("Show the quiet ones", isOn: $all)
                }
                HStack(alignment: .top, spacing: 36) {
                    Grid(alignment: .leading, horizontalSpacing: 16, verticalSpacing: 5) {
                        GridRow { ForEach(["Slot", "Playing", "Now", "Pitch", "Left, right", "At", "Loops", "Bent by", "Effect"], id: \.self) { Text($0).foregroundStyle(.secondary) } }
                        Divider()
                        ForEach(shown) { v in
                            let side = v.d["volume"] as? [Int] ?? [0, 0], bend = part(v.d, "bend"), from = bend["from"] as? [Int] ?? [0, 0], e = part(v.d, "effect")
                            GridRow {
                                Text("\(v.id + 1)")
                                Text(v.d["kind"] as? String ?? "")
                                Text(v.d["phase"] as? String ?? "")
                                Text("\(Int(v.d["hz"] as? Double ?? 0).formatted()) a second")
                                Text("\(side[0]), \(side[1])")
                                Text(String(format: "%05X", number(v.d, "address")))
                                Text(v.d["loop"] as? String ?? "")
                                Text(number(bend, "level") < 5 ? "–" : "\(from[0] + 1), \(from[1] + 1)")
                                Text(number(e, "send") == 0 ? "–" : "\(number(e, "send")) to \(number(e, "to"))")
                            }.font(.callout).monospacedDigit()
                        }
                        if shown.isEmpty { Text("Nothing’s playing").foregroundStyle(.secondary) }
                    }
                    ChipGroup("All Together") {
                        ChipRow("Volume", "\(number(s, "volume")) of 15")
                        ChipRow("The 68000", yes(s["running"]) ? "running, at \(String(number(s, "pc"), radix: 16, uppercase: true))" : "off")
                        ChipRow("Effects out", (s["effects"] as? [Int] ?? []).prefix(4).map(String.init).joined(separator: ", "))
                        ChipRow("The disc’s sound", (s["stereo"] as? [Int] ?? []).map(String.init).joined(separator: ", "))
                    }.frame(minWidth: 200, maxWidth: 280)
                }
            }.padding(20)
        }
    }
}

private struct ControlView: View {
    let h: JSON
    private func processor(_ title: String, _ c: JSON) -> some View {
        let t = part(c, "timer"), k = part(c, "cache"), w = part(c, "watchdog"), d = part(c, "divider")
        return ChipGroup(title) {
            ChipRow("Now", yes(c["on"]) ? (yes(c["sleeping"]) ? "waiting for an interrupt" : "running") + ", at " + hexa(u32(c["pc"])) : "off")
            ChipRow("Cache", yes(k["on"]) ? yes(k["twoWay"]) ? "on, half of it as RAM" : "on" : "off")
            ChipRow("Timer", "\(number(t, "count")), to \(number(t, "a")) and \(number(t, "b"))")
            ChipRow("Watchdog", "\(number(w, "count"))")
            ChipRow("Divided", "\(number(d, "answer")), \(number(d, "left")) left")
            ForEach(Array((c["dma"] as? [JSON] ?? []).enumerated()), id: \.offset) { i, x in copy("DMA \(i)", x, running: yes(x["on"]) && !yes(x["done"])) }
        }
    }
    private func copy(_ name: String, _ x: JSON, running: Bool) -> some View {
        ChipRow(name, "\(hexa(u32(x["from"]))) → \(hexa(u32(x["to"]))), \(number(x, "count").formatted())\(running ? ", running" : "")")
    }
    var body: some View {
        let s = part(h, "scu"), t = part(s, "timers"), p = part(s, "dsp")
        ScrollView {
            HStack(alignment: .top, spacing: 36) {
                VStack(alignment: .leading, spacing: 18) { InterruptRows(h: h) }.frame(maxWidth: 300)
                VStack(alignment: .leading, spacing: 18) {
                    ChipGroup("The SCU’s DMA") {
                        ForEach(Array((s["dma"] as? [JSON] ?? []).enumerated()), id: \.offset) { i, x in
                            copy("Level \(i)", x, running: yes(x["running"]))
                            ChipRow("Starts", yes(x["on"]) ? "\(x["start"] as? String ?? "")\(yes(x["list"]) ? ", from a list" : "")" : "never: it’s off")
                        }
                    }
                    ChipGroup("Its Timers") { ChipRow("Timer 0", yes(t["on"]) ? "at line \(number(t, "line"))" : "off"); ChipRow("Timer 1", yes(t["on"]) ? "\(number(t, "dot")) into it" : "off") }
                    ChipGroup("Its DSP") {
                        ChipRow("Now", yes(p["running"]) ? "running, at \(String(format: "%02X", number(p, "pc")))" : "stopped")
                        ChipRow("A, P", "\(p["a"] ?? 0), \(p["p"] ?? 0)")
                        ChipRow("Instructions run", number(p, "steps").formatted())
                    }
                }.frame(maxWidth: 360)
                VStack(alignment: .leading, spacing: 18) {
                    processor("The Master SH-2", part(h, "master"))
                    processor("The Slave SH-2", part(h, "slave"))
                }.frame(maxWidth: 360)
            }.padding(20).frame(maxWidth: .infinity, alignment: .topLeading)
        }
    }
}

private struct DriveView: View {
    let h: JSON
    var body: some View {
        let d = part(h, "drive"), m = part(h, "smpc"), c = part(h, "cartridge"), parts = d["partitions"] as? [Int] ?? []
        ScrollView {
            HStack(alignment: .top, spacing: 40) {
                ChipGroup("The CD Drive") {
                    ChipRow("Now", d["status"] as? String ?? "")
                    ChipRow("At", "\(d["time"] as? String ?? ""), sector \(number(d, "sector"))")
                    ChipRow("Read", "\(number(d, "sectors").formatted()) sectors")
                    ChipRow("Last asked", d["command"] as? String ?? "")
                    ChipRow("Commands", number(d, "commands").formatted())
                    ChipRow("Buffer", "\(number(d, "free")) of 200 sectors free")
                    ChipRow("Kept in partitions", parts.enumerated().filter { $0.element > 0 }.map { "\($0.offset): \($0.element)" }.joined(separator: ", ").ifEmpty("none"))
                    ChipRow("Flags", names(d["hirq"]))
                    ChipRow("Speed", "\(number(d, "speed"))× the real one’s")
                }.frame(maxWidth: 380)
                VStack(alignment: .leading, spacing: 18) {
                    ChipGroup("SMPC") {
                        ChipRow("Clock", { $0.count == 7 ? String(format: "%d-%02d-%02d, %02d:%02d:%02d", $0[0], $0[1], $0[2], $0[4], $0[5], $0[6]) : "" }(m["clock"] as? [Int] ?? []))
                        ChipRow("Processors", "\(((m["hz"] as? Double ?? Double(number(m, "hz"))) / 1_000_000).formatted(.number.precision(.fractionLength(2)))) MHz")
                        ChipRow("Controllers read", number(m, "polls").formatted())
                    }
                    ChipGroup("Controllers") {
                        ForEach(Array((h["pads"] as? [JSON] ?? []).enumerated()), id: \.offset) { n, p in
                            let kind = p["kind"] as? String ?? "", s = p["sticks"] as? [Int] ?? []
                            ChipRow("Port \(n + 1), \(["pad": "control pad", "analogue": "3D pad", "none": "nothing"][kind] ?? "mouse")", names(p["buttons"]) + (kind == "analogue" ? "; " + s.map(String.init).joined(separator: ", ") : ""))
                        }
                    }
                    ChipGroup("The Slot at the Back") { ChipRow("Has", ["none": "nothing", "backup": "backup memory", "ram1": "1 MB of RAM", "ram4": "4 MB of RAM"][c["kind"] as? String ?? ""] ?? "") }
                }.frame(maxWidth: 340)
            }.padding(20).frame(maxWidth: .infinity, alignment: .topLeading)
        }
    }
}

private extension String { func ifEmpty(_ s: String) -> String { isEmpty ? s : self } }
