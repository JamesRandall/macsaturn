import SaturnKit
import SwiftUI

/// Video memory as it is now: the layers whole, what VDP1's drawing and
/// what with, characters, and the colours.
struct VideoView: View {
    enum Tab: String, CaseIterable, Identifiable { case layers = "Layers", sprites = "Sprites", buffers = "Frame Buffers", cells = "Characters", bitmap = "VDP1’s Memory", colours = "Colours"; var id: Self { self } }
    struct Drawn: Sendable { var image: CGImage?, width = 0, height = 0 }
    struct Command: Identifiable, Sendable { var id: Int, at: Int, name: String, points: [[Int]], textured: Bool, width: Int, height: Int, address: Int, details: String, words: String, skipped: Bool }
    struct Layer: Sendable { var name: String, on: Bool, about: String, priority: Int }
    struct Info: Sendable { var width = 320, height = 224, layers: [Layer] = [], commands: [Command] = [], colours: [Int] = [] }
    @State private var machine = Machine.shared
    @State private var tab: Tab
    @State private var drawn = Drawn()
    @State private var info = Info()
    @State private var layer = "NBG0"
    @State private var address = 0
    @State private var colourCount = 16
    @State private var palette = 0
    @State private var across = 64
    @State private var drawing = false
    @State private var zoom = 1.0
    @State private var selected: Int?
    @State private var chosen = 0
    @State private var at: CGPoint?
    /// The console it last showed.
    @MainActor private(set) static weak var answered: EmulatorHost?
    init(tab: Tab = .layers) { _tab = State(initialValue: tab) }

    private var what: (String, [String: any Sendable]) {
        switch tab {
        case .layers: ("layer", ["layer": layer])
        case .sprites: selected.flatMap { n in info.commands.first { $0.id == n && $0.textured } } == nil ? ("framebuffer", [:]) : ("sprite", ["number": selected ?? 0])
        case .buffers: ("framebuffer", ["drawing": drawing])
        case .cells: ("cells", ["address": address, "palette": palette, "colours": colourCount, "columns": 32, "rows": 64])
        case .bitmap: ("bitmap", ["address": address, "palette": palette, "colours": colourCount, "width": across, "height": 512])
        case .colours: ("palette", [:])
        }
    }
    /// Sprites are small.
    private var scale: Double { tab == .sprites && what.0 == "sprite" ? max(zoom, 4) : zoom }

    var body: some View {
        HSplitView {
            Group { if tab == .colours { colours } else { picture } }
                .frame(minWidth: 460, maxWidth: .infinity, minHeight: 420, maxHeight: .infinity).background(Color(white: 0.12))
            side.frame(minWidth: 300, idealWidth: 340, maxWidth: 460)
        }
        .navigationTitle("Video Memory")
        .navigationSubtitle(subtitle)
        .toolbar {
            ToolbarItem(placement: .principal) { Picker("Show", selection: $tab) { ForEach(Tab.allCases) { Text($0.rawValue).tag($0) } }.pickerStyle(.segmented) }
            ToolbarItem { Picker("Zoom", selection: $zoom) { ForEach([0.5, 1, 2, 3, 4], id: \.self) { Text("\($0.formatted())×").tag($0) } } }
            ToolbarItem { Button { copy() } label: { Label("Copy", systemImage: "doc.on.doc") }.help("Copy the picture") }
        }
        .onChange(of: machine.consoles) { (drawn, info, selected, address, palette) = (Drawn(), Info(), nil, 0, 0) }
        .onChange(of: tab) { (address, palette, selected) = (0, 0, nil) }
        .task(id: "\(machine.consoles) \(tab) \(layer) \(address) \(palette) \(colourCount) \(across) \(drawing) \(selected ?? -1)") {
            while !Task.isCancelled {
                let (w, a) = what
                let h = machine.host
                if let r = try? await h?.answer({ s in (Self.draw(s, w, a), Self.look(s)) }) {
                    if Task.isCancelled { return }
                    Self.answered = h
                    (drawn, info) = r
                }
                // (A whole layer is a lot to draw, and the console waits while it is.)
                try? await Task.sleep(for: .milliseconds(machine.paused ? 300 : tab == .layers ? 400 : 150))
            }
        }
        .overlay { if !machine.isOn { ContentUnavailableView("The console’s off", systemImage: "power") } }
    }

    nonisolated private static func draw(_ s: Saturn, _ what: String, _ a: [String: any Sendable]) -> Drawn {
        guard let p = s.picture(of: what, a) else { return Drawn() }
        return Drawn(image: CGImage.pixels(p.pixels, width: p.width, height: p.height, alpha: true), width: p.width, height: p.height)
    }
    nonisolated private static func look(_ s: Saturn) -> Info {
        let h = s.object("hardware"), p = h["picture"] as? JSON ?? [:]
        var i = Info(width: p["width"] as? Int ?? 320, height: p["height"] as? Int ?? 224)
        i.layers = (h["layers"] as? [JSON] ?? []).map { Layer(name: $0["name"] as? String ?? "", on: $0["on"] as? Bool ?? false, about: $0["about"] as? String ?? "", priority: $0["priority"] as? Int ?? 0) }
        i.commands = s.list("sprites", ["max": 2048]).map { d in
            let n = { (k: String) in d[k] as? Int ?? 0 }, yes = { (k: String) in d[k] as? Bool ?? false }
            let details = [yes("gouraud") ? "gouraud" : "", yes("halfTransparent") ? "half see-through" : "", yes("mesh") ? "mesh" : "", yes("flipX") ? "↔" : "", yes("flipY") ? "↕" : ""].filter { !$0.isEmpty }.joined(separator: ", ")
            return Command(id: n("number"), at: n("at"), name: d["name"] as? String ?? "", points: d["points"] as? [[Int]] ?? [], textured: yes("textured"), width: n("width"), height: n("height"), address: n("address"),
                           details: details, words: d["words"] as? String ?? "", skipped: yes("skipped"))
        }
        i.colours = (s.picture(of: "palette")?.pixels ?? []).map { Int($0 & 0xFF) << 16 | Int($0 & 0xFF00) | Int($0 >> 16 & 0xFF) }
        return i
    }

    private var subtitle: String {
        guard machine.isOn else { return "" }
        guard let p = at, tab != .colours else { return "\(info.width) × \(info.height)" }
        let (x, y) = (Int(p.x), Int(p.y))
        if tab == .cells {
            let bytes = [16: 32, 256: 64, 2048: 128, 32768: 128][colourCount] ?? 32
            return String(format: "Character at 0x%05X", address + (y / 8 * 32 + x / 8) * bytes)
        }
        return "\(x), \(y)"
    }

    private var picture: some View {
        ScrollView([.horizontal, .vertical]) {
            ZStack(alignment: .topLeading) {
                if let i = drawn.image { Image(decorative: i, scale: 1).resizable().interpolation(.none).frame(width: Double(drawn.width) * scale, height: Double(drawn.height) * scale) }
                else { Text(tab == .layers ? "\(layer) is off" : "Nothing there").foregroundStyle(.secondary).padding(40) }
            }
            .background(Color(white: 0.2))
            .contentShape(Rectangle())
            .onContinuousHover { if case .active(let p) = $0 { at = CGPoint(x: p.x / scale, y: p.y / scale) } else { at = nil } }
            .clipped()
            .padding(16)
        }
    }

    private var colours: some View {
        ScrollView {
            LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: 1), count: 32), spacing: 1) {
                ForEach(Array(info.colours.enumerated()), id: \.offset) { n, c in
                    Rectangle().fill(colour(c)).aspectRatio(1, contentMode: .fit)
                        .overlay { if n == chosen { Rectangle().strokeBorder(.white, lineWidth: 2) } }
                        .onTapGesture { chosen = n }.accessibilityLabel("Colour \(n)")
                }
            }.padding(16)
        }
    }

    @ViewBuilder private var side: some View {
        switch tab {
        case .layers:
            Form {
                Section {
                    Picker("Layer", selection: $layer) { ForEach(["NBG0", "NBG1", "NBG2", "NBG3", "RBG0", "RBG1"], id: \.self) { n in Text(n + (info.layers.first { $0.name == n }?.on == true ? "" : " (off)")).tag(n) } }
                    if let l = info.layers.first(where: { $0.name == layer }), l.on {
                        LabeledContent("Is", value: l.about)
                        LabeledContent("Priority", value: "\(l.priority) of 7")
                    }
                }
                Section { LayerSwitches() } footer: { Text("It’s the whole layer, before it’s scrolled, zoomed or turned. Take layers away to see what’s behind them.").foregroundStyle(.secondary) }
            }.formStyle(.grouped)
        case .sprites:
            VStack(spacing: 0) {
                Table(info.commands, selection: $selected) {
                    TableColumn("") { s in Text("\(s.id)").foregroundStyle(s.skipped ? .tertiary : .primary) }.width(32)
                    TableColumn("Draws") { s in Text(s.name).foregroundStyle(s.skipped ? .tertiary : .primary) }.width(min: 90, ideal: 110)
                    TableColumn("At") { s in Text(s.points.first.map { "\($0[0]), \($0[1])" } ?? "") }.width(64)
                    TableColumn("Size") { s in Text(s.textured ? "\(s.width)×\(s.height)" : "") }.width(56)
                    TableColumn("With") { s in Text(s.details) }.width(min: 60, ideal: 90)
                }.monospacedDigit()
                if let s = selected.flatMap({ n in info.commands.first { $0.id == n } }) {
                    VStack(alignment: .leading, spacing: 5) {
                        ChipRow("Kept at", String(format: "0x%05X", s.at))
                        if s.textured { ChipRow("Its picture’s at", String(format: "0x%05X", s.address)) }
                        ChipRow("Corners", s.points.map { "(\($0[0]), \($0[1]))" }.joined(separator: " "))
                        Text(s.words).font(.system(size: 10, design: .monospaced)).foregroundStyle(.secondary).textSelection(.enabled)
                    }.padding(12)
                }
            }
        case .buffers:
            Form {
                Section { Picker("Which", selection: $drawing) { Text("The one that’s shown").tag(false); Text("The one being drawn").tag(true) }.pickerStyle(.radioGroup).labelsHidden() }
                Section { Text("VDP1 draws in one while the other’s shown, and then they change over.").foregroundStyle(.secondary) }
            }.formStyle(.grouped)
        case .cells, .bitmap:
            Form {
                Section {
                    LabeledContent("From", value: String(format: "0x%05X", address))
                    Stepper("A page", value: $address, in: 0...0x7F000, step: 0x4000)
                    Stepper("A little", value: $address, in: 0...0x7FF00, step: 0x100)
                    Picker("Colours", selection: $colourCount) { Text("16").tag(16); Text("256").tag(256); if tab == .cells { Text("2048").tag(2048) }; Text("32,768").tag(32768) }
                    if colourCount <= 256 { Stepper("Palette \(palette)", value: $palette, in: 0...(colourCount == 16 ? 127 : 7)) }
                    if tab == .bitmap { Picker("Across", selection: $across) { ForEach([8, 16, 24, 32, 48, 64, 128, 256, 512], id: \.self) { Text("\($0)").tag($0) } } }
                }
                Section { Text(tab == .cells ? "Memory says nothing of how its pictures are kept: whatever shows them does. Try the ways until one looks right." : "VDP1’s pictures can be any multiple of 8 across: when it’s right, they line up.").foregroundStyle(.secondary) }
            }.formStyle(.grouped)
        case .colours:
            Form {
                Section("Colour \(chosen)") {
                    let c = info.colours.indices.contains(chosen) ? info.colours[chosen] : 0
                    RoundedRectangle(cornerRadius: 8).fill(colour(c)).frame(height: 70)
                    LabeledContent("Red, green, blue", value: "\(c >> 16 & 255), \(c >> 8 & 255), \(c & 255)")
                    LabeledContent("Palette", value: "\(chosen / 16) of 16 colours, \(chosen / 256) of 256")
                    ColorPicker("Change it", selection: Binding(get: { colour(c) }, set: { change($0) }), supportsOpacity: false)
                }
                Section { Text("Every layer shares these. A dot of colour 0 is usually clear.").foregroundStyle(.secondary) }
            }.formStyle(.grouped)
        }
    }

    /// (How they're kept is up to the program: 15 bits in a word, or 24 in a long.)
    private func change(_ c: Color) {
        guard let n = NSColor(c).usingColorSpace(.sRGB) else { return }
        let v = [n.redComponent, n.greenComponent, n.blueComponent], number = chosen
        guard let h = machine.host else { return }
        h.send { s in
            let long = ((s.object("hardware")["picture"] as? JSON)?["colourMode"] as? String ?? "").contains("24 bits")
            let packed = v.enumerated().reduce(0) { $0 | Int(($1.element * (long ? 255 : 31)).rounded()) << ($1.offset * (long ? 8 : 5)) }
            _ = try? s.command("poke", ["space": "cram", "address": number * (long ? 4 : 2), "value": packed, "size": long ? 4 : 2])
        }
    }
    private func copy() {
        guard let i = drawn.image else { return }
        NSPasteboard.general.clearContents()
        NSPasteboard.general.writeObjects([NSImage(cgImage: i, size: .zero)])
    }
}

func colour(_ rgb: Int) -> Color { Color(red: Double(rgb >> 16 & 255) / 255, green: Double(rgb >> 8 & 255) / 255, blue: Double(rgb & 255) / 255) }
