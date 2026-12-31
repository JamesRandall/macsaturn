import SaturnKit
import CGtk
import Foundation

/// Video memory as it is now: the layers whole, what VDP1's drawing and
/// what with, characters, and the colours.
@MainActor
enum VideoWindow {
    enum Tab: String, CaseIterable { case layers = "Layers", sprites = "Sprites", buffers = "Frame Buffers", cells = "Characters", bitmap = "VDP1’s Memory", colours = "Colours" }
    /// The console it last showed.
    fileprivate(set) static weak var answered: EmulatorHost?
    static func make() -> Window { make(.layers) }
    static func make(_ tab: Tab) -> Window { VideoView(tab).window }
}

@MainActor
private final class VideoView {
    struct Command: Equatable, Sendable { var id: Int, at: Int, name: String, points: [[Int]], textured: Bool, width: Int, height: Int, address: Int, details: String, words: String, skipped: Bool }
    struct Layer: Sendable { var name: String, on: Bool, about: String, priority: Int }
    struct Info: Sendable { var width = 320, height = 224, layers: [Layer] = [], commands: [Command] = [], colours: [Int] = [] }
    /// What's asked for: which picture, and all that's been chosen for it.
    struct Question: Equatable, Sendable { var name: String, words: [String: String] = [:], numbers: [String: Int] = [:], drawing: Bool? = nil }
    private var m: Machine { .shared }
    private var tab: VideoWindow.Tab { didSet { (address, palette, selected) = (0, 0, nil); changed() } }
    private var info = Info(), layer = "NBG0", address = 0, colourCount = 16, palette = 0, across = 64, drawing = false, zoom = 1.0, chosen = 0
    private var selected: Int?, at: (x: Int, y: Int)?
    private let picture = DotView(), title = WindowTitle("Video Memory"), left = Stack(), right = Stack(), nothing = Label("", style: "video-nothing"), consoleOff = StatusPage(icon: "system-shutdown-symbolic", title: "The console’s off").style("background")
    private let layerRow: ComboRow, layerIs = ActionRow("Is"), layerPriority = ActionRow("Priority")
    private let commands = Table(), command = FactsView(), words = Label("", style: "mono", "dim-label").xalign(0).wrap().selectable().focusable(false)
    private let from = ActionRow("From"), page = SpinRow("A page", value: 0, range: 0...31), little = SpinRow("A little", value: 0, range: 0...63), counts = ComboRow("Colours", items: []), palettes = SpinRow("Palette", value: 0, range: 0...127), widths: ComboRow, memoryNote = Label("", style: "dim-label").xalign(0).wrap()
    private let swatches: DrawingArea, one: DrawingArea, colourFacts = FactsView(), picker = gtk_color_dialog_button_new(gtk_color_dialog_new())!
    private var filling = false
    private(set) var window: Window!
    private static let layers = ["NBG0", "NBG1", "NBG2", "NBG3", "RBG0", "RBG1"], acrosses = [8, 16, 24, 32, 48, 64, 128, 256, 512]

    init(_ t: VideoWindow.Tab) {
        tab = t
        weak var me: VideoView?
        layerRow = ComboRow("Layer", items: Self.layers)
        widths = ComboRow("Across", items: Self.acrosses.map(String.init), selected: 5)
        swatches = DrawingArea { c, w, _ in me?.drawColours(c, w) }
        one = DrawingArea(height: 70) { c, w, h in if let me { c.paint(Paint(me.colour)); c.roundedRectangle(0, 0, w, h, radius: 8); c.fill() } }
        me = self
        picture.zoom = 1
        // (Something of its own behind it, to show where it's clear.)
        picture.area.style("video-clear")
        let view = Overlay(ScrolledWindow(picture.area.align(horizontal: GTK_ALIGN_CENTER, vertical: GTK_ALIGN_CENTER).margin(16))) { nothing.align(horizontal: GTK_ALIGN_CENTER, vertical: GTK_ALIGN_CENTER).canTarget(false) }
        left.add(view, name: "picture").add(ScrolledWindow(swatches.margin(16), horizontal: GTK_POLICY_NEVER), name: "colours").expand()
        left.style("video-back")
        sides()
        let zooms = [0.5, 1, 2, 3, 4], zoomer = DropDown(zooms.map { "\($0.formatted())×" }, selected: 1) { [unowned self] in zoom = zooms[$0]; scale() }.tooltip("Zoom")
        let group = ToggleGroup(VideoWindow.Tab.allCases.map(\.rawValue), selected: VideoWindow.Tab.allCases.firstIndex(of: t)!) { [unowned self] in tab = VideoWindow.Tab.allCases[$0] }
        let copy = Button(icon: "edit-copy-symbolic") { [unowned self] in if let i = picture.image?.png { Clipboard.setPNG(i) } }.tooltip("Copy the picture")
        let both = Paned(.horizontal, start: left, end: right.size(width: 360), position: 780).resizes(start: true, end: false)
        window = toolWindow("Video Memory", 1160, 740, header: HeaderBar(title: title).start(group).end(copy).end(zoomer), Overlay(both) { consoleOff }.expand())
        window.minimumSize(width: 960, height: 480)
        window.keep(self)

        let motion = MotionController()
        motion.onMotion { [unowned self] x, y in at = picture.dot(x, y); say() }
        motion.onLeave { [unowned self] in at = nil; say() }
        picture.area.add(motion)
        swatches.onClick { [unowned self] _, x, y in
            let each = Double(swatches.width) / 32, n = Int(y / each) * 32 + min(31, Int(x / each))
            if info.colours.indices.contains(n) { chosen = n; settle() }
        }
        window.track { [unowned self] in
            _ = m.consoles
            (info, selected, address, palette) = (Info(), nil, 0, 0)
            consoleOff.isVisible = !m.isOn
            picture.show(nil)
            settle()
        }
        // (A whole layer is a lot to draw, and the console waits while it is.)
        poll(both, { [unowned self] in m.paused ? 300 : tab == .layers ? 400 : 150 }, { [unowned self] in
            let w = what
            return { s in (w, Self.draw(s, w), Self.look(s)) }
        }) { [unowned self] (w: Question, i: CGImage?, n: Info) in
            // (Something else may have been asked for since.)
            guard w == what else { return }
            VideoWindow.answered = m.host
            if tab != .colours { picture.show(i) }
            let old = info.commands
            info = n
            if n.commands != old { commands.reload(count: n.commands.count) }
            settle()
        }
        changed()
    }

    private var what: Question {
        switch tab {
        case .layers: Question(name: "layer", words: ["layer": layer])
        case .sprites: selected.flatMap { n in info.commands.first { $0.id == n && $0.textured } } == nil ? Question(name: "framebuffer") : Question(name: "sprite", numbers: ["number": selected ?? 0])
        case .buffers: Question(name: "framebuffer", drawing: drawing)
        case .cells: Question(name: "cells", numbers: ["address": address, "palette": palette, "colours": colourCount, "columns": 32, "rows": 64])
        case .bitmap: Question(name: "bitmap", numbers: ["address": address, "palette": palette, "colours": colourCount, "width": across, "height": 512])
        case .colours: Question(name: "palette")
        }
    }
    nonisolated private static func draw(_ s: Saturn, _ q: Question) -> CGImage? {
        var a: JSON = q.words
        for (k, v) in q.numbers { a[k] = v }
        if let d = q.drawing { a["drawing"] = d }
        return s.picture(of: q.name, a).flatMap { CGImage.pixels($0.pixels, width: $0.width, height: $0.height, alpha: true) }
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

    /// Another tab, or another thing in it.
    private func changed() {
        at = nil
        left.visible = tab == .colours ? "colours" : "picture"
        right.visible = tab == .bitmap ? VideoWindow.Tab.cells.rawValue : tab.rawValue
        picture.show(nil)
        settle()
    }
    /// Sprites are small.
    private func scale() { let z = tab == .sprites && what.name == "sprite" ? max(zoom, 4) : zoom; if picture.zoom != z { picture.zoom = z } }

    private func say() {
        var s = m.isOn ? "\(info.width) × \(info.height)" : ""
        if m.isOn, let p = at, tab != .colours {
            let bytes = [16: 32, 256: 64, 2048: 128, 32768: 128][colourCount] ?? 32
            s = tab == .cells ? String(format: "Character at 0x%05X", address + (p.y / 8 * 32 + p.x / 8) * bytes) : "\(p.x), \(p.y)"
        }
        title.subtitle = s
    }

    /// Brings everything at the side up to date.
    private func settle() {
        filling = true
        defer { filling = false }
        say()
        scale()
        nothing.isVisible = m.isOn && picture.image == nil
        nothing.text = tab == .layers ? "\(layer) is off" : "Nothing there"
        picture.area.isVisible = picture.image != nil
        switch tab {
        case .layers:
            layerRow.setItems(Self.layers.map { n in n + (info.layers.first { $0.name == n }?.on == true ? "" : " (off)") }, selected: Self.layers.firstIndex(of: layer) ?? 0)
            let l = info.layers.first { $0.name == layer && $0.on }
            layerIs.isVisible = l != nil
            layerPriority.isVisible = l != nil
            if let l { layerIs.subtitle = l.about; layerPriority.subtitle = "\(l.priority) of 7" }
        case .sprites:
            let s = selected.flatMap { n in info.commands.first { $0.id == n } }
            command.box.isVisible = s != nil
            words.isVisible = s != nil
            guard let s else { return }
            command.show([Facts("\(s.id): \(s.name)", [("Kept at", String(format: "0x%05X", s.at)), s.textured ? ("Its picture’s at", String(format: "0x%05X", s.address)) : nil,
                                                       ("Corners", s.points.map { "(\($0.map(String.init).joined(separator: ", ")))" }.joined(separator: " "))])])
            if words.text != s.words { words.text = s.words }
        case .buffers: break
        case .cells, .bitmap:
            from.subtitle = String(format: "0x%05X", address)
            page.value = Double(address / 0x4000)
            little.value = Double(address % 0x4000 / 0x100)
            if tab == .bitmap, colourCount == 2048 { colourCount = 16 }
            counts.setItems(colourCounts.map { $0.formatted() }, selected: colourCounts.firstIndex(of: colourCount) ?? 0)
            palettes.isVisible = colourCount <= 256
            palettes.value = Double(palette)
            widths.isVisible = tab == .bitmap
            memoryNote.text = tab == .cells ? "Memory says nothing of how its pictures are kept: whatever shows them does. Try the ways until one looks right." : "VDP1’s pictures can be any multiple of 8 across: when it’s right, they line up."
        case .colours:
            let c = colour, (r, g, b) = (c >> 16 & 255, c >> 8 & 255, c & 255)
            colourFacts.show([Facts("Colour \(chosen)", [("Red, green, blue", "\(r), \(g), \(b)"), ("Palette", "\(chosen / 16) of 16 colours, \(chosen / 256) of 256")])])
            var v = GdkRGBA(red: Float(r) / 255, green: Float(g) / 255, blue: Float(b) / 255, alpha: 1)
            if let now = gtk_color_dialog_button_get_rgba(cast(picker)), gdk_rgba_equal(now, &v) == 0 { gtk_color_dialog_button_set_rgba(cast(picker), &v) }
            swatches.contentSize(height: Int32(Double(max(320, swatches.width)) / 32 * Double((info.colours.count + 31) / 32)))
            swatches.queueDraw()
            one.queueDraw()
        }
    }
    private var colourCounts: [Int] { tab == .cells ? [16, 256, 2048, 32768] : [16, 256, 32768] }

    // MARK: Colours

    private var colour: Int { info.colours.indices.contains(chosen) ? info.colours[chosen] : 0 }
    private func drawColours(_ c: Cairo, _ w: Double) {
        let each = w / 32
        for (n, v) in info.colours.enumerated() {
            let x = Double(n % 32) * each, y = Double(n / 32) * each
            c.paint(Paint(v))
            c.rectangle(x, y, each - 1, each - 1)
            c.fill()
            if n == chosen { c.color(1, 1, 1); c.rectangle(x + 1, y + 1, each - 3, each - 3); c.stroke(width: 2) }
        }
    }
    /// (How they're kept is up to the program: 15 bits in a word, or 24 in a long.)
    private func change(_ c: GdkRGBA) {
        let v = [c.red, c.green, c.blue], number = chosen
        m.host?.send { s in
            let long = ((s.object("hardware")["picture"] as? JSON)?["colourMode"] as? String ?? "").contains("24 bits")
            let packed = v.enumerated().reduce(0) { $0 | Int(($1.element * (long ? 255 : 31)).rounded()) << ($1.offset * (long ? 8 : 5)) }
            _ = try? s.command("poke", ["space": "cram", "address": number * (long ? 4 : 2), "value": packed, "size": long ? 4 : 2])
        }
    }

    // MARK: The side

    private func sides() {
        func note(_ s: String) -> Label { Label(s, style: "dim-label").xalign(0).wrap() }
        func add(_ t: VideoWindow.Tab, _ w: [Widget]) { right.add(ScrolledWindow(Box(.vertical, spacing: 16) { w }.margin(16), horizontal: GTK_POLICY_NEVER), name: t.rawValue) }
        layerRow.object.onChange("selected") { [unowned self] in if !filling, layer != Self.layers[layerRow.selected] { layer = Self.layers[layerRow.selected]; changed() } }
        layerIs.style("property"); layerPriority.style("property"); from.style("property")
        add(.layers, [PreferencesGroup { layerRow; layerIs; layerPriority }, ChipsWindow.layers(), note("It’s the whole layer, before it’s scrolled, zoomed or turned. Take layers away to see what’s behind them.")])

        let s = { [unowned self] (n: Int) in info.commands[n] }
        commands.column("", width: 44) { "\(s($0).id)" + (s($0).skipped ? " –" : "") }
        commands.column("Draws", expand: true) { s($0).name }
        commands.column("At", width: 74) { s($0).points.first.map { "\($0[0]), \($0[1])" } ?? "" }
        commands.column("Size", width: 66) { s($0).textured ? "\(s($0).width)×\(s($0).height)" : "" }
        commands.column("With", width: 70) { s($0).details }
        commands.onSelectionChanged { [unowned self] in
            // (The list's made again all the time, which chooses nothing for a moment.)
            guard let n = $0.first, info.commands.indices.contains(n), selected != info.commands[n].id else { return }
            selected = info.commands[n].id
            settle()
        }
        right.add(Box(.vertical) { ScrolledWindow(commands).expand(); Box(.vertical, spacing: 6) { command.box; words }.margin(12) }, name: VideoWindow.Tab.sprites.rawValue)

        let shown = CheckButton("The one that’s shown", isOn: true), drawn = CheckButton("The one being drawn") { [unowned self] in if drawing != $0 { drawing = $0; changed() } }.group(with: shown)
        add(.buffers, [Box(.vertical, spacing: 6) { shown; drawn }, note("VDP1 draws in one while the other’s shown, and then they change over.")])

        func moved(_ r: SpinRow, _ set: @escaping (Int) -> Void) { r.object.onChange("value") { [unowned self] in if !filling { set(Int(r.value)); settle() } } }
        moved(page) { [unowned self] in address = $0 * 0x4000 + address % 0x4000 }
        moved(little) { [unowned self] in address = address / 0x4000 * 0x4000 + $0 * 0x100 }
        moved(palettes) { [unowned self] in palette = $0 }
        counts.object.onChange("selected") { [unowned self] in
            guard !filling, colourCounts.indices.contains(counts.selected), colourCount != colourCounts[counts.selected] else { return }
            colourCount = colourCounts[counts.selected]
            filling = true
            adw_spin_row_set_range(cast(palettes.widget), 0, colourCount == 16 ? 127 : 7)
            palette = min(palette, colourCount == 16 ? 127 : 7)
            settle()
        }
        widths.object.onChange("selected") { [unowned self] in if !filling { across = Self.acrosses[widths.selected] } }
        page.tooltip("0x4000 at a time")
        little.tooltip("0x100 at a time")
        add(.cells, [PreferencesGroup { from; page; little; counts; palettes; widths }, memoryNote])

        GObjectRef(picker).onChange("rgba") { [unowned self] in if !filling, let c = gtk_color_dialog_button_get_rgba(cast(picker))?.pointee { change(c) } }
        add(.colours, [one, colourFacts.box, Widget(cast(picker) as WidgetPointer).tooltip("Change it"), note("Every layer shares these. A dot of colour 0 is usually clear.")])
    }
}
