import SaturnKit
import CGtk
import Foundation

/// The first thing MacSaturn shows (unless Preferences says otherwise): its
/// three parts, the console, the Game Library and the debugger, and things
/// worth trying.
@MainActor
enum WelcomeWindow {
    private static var m: Machine { .shared }
    private static func go(_ run: () -> Void) { run(); Windows.dismiss(.welcome) }
    private static func play(_ n: Int) { if let u = Included.all[n].url { m.open(u) } }

    static func make() -> Window {
        let hero = Box(.horizontal, spacing: 32) {
            Box(.vertical, spacing: 12) {
                Label("Welcome to", style: "title-2", "dim-label").xalign(0)
                Label(App.name, style: "hero").xalign(0)
                Label("The Sega Saturn, on your computer. Put a disc in and play, look through your library, or take the whole machine apart while it runs.", style: "title-4", "dim-label").xalign(0).wrap().maxWidthChars(48)
                PadButtonRow.make(20).align(horizontal: GTK_ALIGN_START)
            }.expand(horizontal: true).align(vertical: GTK_ALIGN_CENTER)
            RingScreen.make().align(vertical: GTK_ALIGN_CENTER)
        }
        let cards = Box(.horizontal, spacing: 18) {
            card("first", "The Console", "Japanese, American or European, whichever the disc wants. It starts with \(App.name)’s own free BIOS, or yours. Plug in a controller, or play from the keyboard. Rewind when it goes wrong.", Art.disc()) {
                if let g = GameLibrary.shared.recent.first { Button("Continue \(g.title)") { go { m.open(g.url, resume: m.hasResume(g.url)) } }.tooltip("Pick up where you left off") }
                Button("Try a Demo") { go { play(0) } }.tooltip("One of the programs that come with \(App.name)")
                Button("Open a Disc…") { m.openDisc() }.style("first").tooltip("CUE and BIN, CHD, ISO, CCD or MDS, zipped or not. Or an ELF, or SH-2 source")
            }
            card("second", "Game Library", "Drag in your disc images, or a whole folder of them, and they’re sorted, named and ready. With the Saturn Classics, a Top 25 to look out on your shelves.", Art.covers()) {
                Button("Browse Games") { go { Windows.open(.library) } }.style("second")
            }
            card("third", "The Debugger", "Step forwards, or backwards. Watch memory, look inside video memory, follow either processor, silence a sound, hide a layer, and see which routine is eating the frame.", Art.code()) {
                Button("Look at Video Memory") { go { Windows.open(.console); Windows.open(.video) } }
                Button("Open the Debugger") { go { Windows.open(.console); Windows.open(.debugger) } }.style("third")
            }
        }.homogeneous()
        let explore = Box(.horizontal, spacing: 12) {
            tile("network-server-symbolic", "Let an AI drive", "Connect an agent with MCP") { Windows.open(.agentSetup) }
            tile("weather-clear-night-symbolic", "Go round a planet", "Both processors, flat out") { go { play(1) } }
            tile("document-edit-symbolic", "Write something", "Open SH-2 source, and it runs") { go { play(2); Windows.open(.debugger) } }
            tile("starred-symbolic", "What’s new in \(WhatsNew.version)", "Everything in this version", new: WhatsNew.unseen) { Windows.open(.whatsNew) }
        }.homogeneous()
        let all = LaunchScreen.allCases
        let launch = DropDown(all.map(\.title), selected: all.firstIndex(of: LaunchScreen.preference) ?? 0) { AppSettings.store.set(all[$0].rawValue, forKey: LaunchScreen.key) }
        let footer = Box(.horizontal, spacing: 10) {
            Label("When \(App.name) opens, show", style: "dim-label")
            launch
            Spacer()
            Label("Menu ▸ Welcome to \(App.name) brings this back.", style: "dim-label")
        }
        let body = Box(.vertical, spacing: 24) { hero; cards; Label("Things to Try", style: "heading", "dim-label").xalign(0); explore; footer }.margin(top: 0, bottom: 22, start: 36, end: 36)
        let w = toolWindow("Welcome to \(App.name)", 1080, 960, header: HeaderBar(title: Label("")), ScrolledWindow(body, horizontal: GTK_POLICY_NEVER).expand())
        w.style("home")
        // (It's dark whatever the rest of the desktop is.)
        w.minimumSize(width: 900, height: 480)
        body.onDropFiles { u, _, _ in
            guard let f = u.first(where: Machine.canOpen) else { return false }
            go { m.open(f) }
            return true
        }
        // A disc chosen from here has gone in.
        let before = m.consoles
        w.track { if m.consoles != before { MainLoop.after(0) { w.close() } } }
        return w
    }

    private static func card(_ style: String, _ title: String, _ blurb: String, _ art: Widget, @WidgetList _ actions: () -> [Widget]) -> Widget {
        Box(.vertical, spacing: 12) {
            art.size(height: 132)
            Label(title, style: "title-2").xalign(0)
            Label(blurb, style: "dim-label").xalign(0).wrap().align(vertical: GTK_ALIGN_START).expand(vertical: true)
            Box(.vertical, spacing: 8, actions)
        }.style("home-card", style)
    }
    private static func tile(_ icon: String, _ title: String, _ detail: String, new: Bool = false, _ run: @escaping () -> Void) -> Widget {
        Button(child: Box(.horizontal, spacing: 12) {
            Icon(icon, size: 22)
            Box(.vertical, spacing: 2) { Label(title, style: "heading").xalign(0).ellipsize(); Label(detail, style: "caption", "dim-label").xalign(0).ellipsize() }.expand(horizontal: true)
            if new { Label("New", style: "new").align(vertical: GTK_ALIGN_CENTER) }
        }, run).style("explore")
    }
}

/// Something that moves, drawn so many times a second while it can be seen.
@MainActor
func moving(_ width: Int32, _ height: Int32, _ perSecond: Double, _ draw: @escaping @MainActor (Cairo, Double, Double, Double) -> Void) -> DrawingArea {
    let from = Date.now.timeIntervalSinceReferenceDate.truncatingRemainder(dividingBy: 3600), started = CACurrentMediaTime()
    let d = DrawingArea(width: width, height: height) { c, w, h in draw(c, w, h, from + CACurrentMediaTime() - started) }
    var last = 0.0
    d.onTick { _ in
        let t = CACurrentMediaTime()
        if t - last >= 1 / perSecond - 0.004 { last = t; d.queueDraw() }
        return true
    }
    return d.canTarget(false)
}

/// The pad's bottom row, in the colours it had outside America.
@MainActor
enum PadButtonRow {
    static func make(_ s: Double) -> Widget {
        DrawingArea(width: Int32(s * 5.1), height: Int32(s * 1.75)) { c, _, h in
            for (i, l) in ["A", "B", "C"].enumerated() {
                let r = s * 0.675, x = r + Double(i) * s * 1.85, y = h / 2 + Double(1 - i) * s * 0.16
                c.circle(x, y, radius: r)
                c.glow(x - r * 0.3, y - r * 0.5, s * 1.2, [(Look.buttons[i], 1), (Look.buttons[i].darker(0.45), 1)])
                let font = "Sans Heavy \(Int(s * 0.7))px", m = c.measure(l, font: font)
                c.color(1, 1, 1, 0.95)
                c.text(l, x: x - m.width / 2, y: y - m.height / 2, font: font)
            }
        }.canTarget(false)
    }
}

extension Cairo {
    /// Fills what's been drawn, from one colour in the middle to another round the edge.
    func glow(_ x: Double, _ y: Double, _ radius: Double, _ colours: [(Paint, Double)]) {
        let p = cairo_pattern_create_radial(x, y, 0, x, y, radius)
        for (i, c) in colours.enumerated() { cairo_pattern_add_color_stop_rgba(p, Double(i) / Double(max(1, colours.count - 1)), c.0.r, c.0.g, c.0.b, c.1) }
        cairo_set_source(context, p)
        cairo_fill(context)
        cairo_pattern_destroy(p)
    }
}

/// What the console was good at: a floor that turns and goes on for ever,
/// and things of many sides, shaded, in front of it.
@MainActor
enum RingScreen {
    private static let across = 128, down = 81
    private static let stars: [(Int, Int, Double)] = (0..<54).map { i in ((i * i * 37 + i * 53 + 13) % across, (i * i * 13 + i * 23 + 7) % 46, 0.3 + 0.6 * Double(i % 4) / 3) }

    static func make() -> Widget {
        moving(420, 270, 30) { c, w, h, t in
            c.color(0.09, 0.09, 0.09); c.roundedRectangle(0, 0, w, h, radius: 20); c.fill()
            c.save()
            c.roundedRectangle(10, 10, w - 20, h - 20, radius: 14)
            c.clip()
            if let i = draw(t) {
                // (A dot's as wide as it's high: any more of the floor than there's room for is cut off.)
                let dot = (w - 20) / Double(across)
                c.image(PlatformImage(i), x: 10, y: 10, width: w - 20, height: dot * Double(down), smooth: false)
            }
            c.color(0, 0, 0, 0.16)
            for y in stride(from: 10.0, to: h - 10, by: 3) { c.rectangle(10, y, w - 20, 1) }
            c.fill()
            c.restore()
            c.color(1, 1, 1, 0.14); c.roundedRectangle(10.5, 10.5, w - 21, h - 21, radius: 14); c.stroke(width: 1)
        }.accessibleLabel("A world with rings and two moons, over a floor that turns")
    }

    private static func draw(_ t: Double) -> CGImage? {
        let far = 47
        var px = [(r: Double, g: Double, b: Double)](repeating: (0.09, 0.09, 0.09), count: across * down)
        func dot(_ x: Int, _ y: Int, _ w: Int, _ h: Int, _ c: Paint, _ a: Double = 1) {
            for v in max(0, y)..<max(0, y, min(down, y + h)) { for u in max(0, x)..<max(0, x, min(across, x + w)) {
                let o = px[v * across + u]
                px[v * across + u] = (o.r + (c.r - o.r) * a, o.g + (c.g - o.g) * a, o.b + (c.b - o.b) * a)
            } }
        }
        let white = Paint(1, 1, 1), black = Paint(0, 0, 0)
        for y in stride(from: 0, to: far, by: 3) { let f = Double(y) / Double(far); dot(0, y, across, 3, Paint(0.03 + f * f * 0.24, 0.035 + f * f * 0.13, 0.09 + f * 0.13)) }
        for (i, s) in stars.enumerated() { dot(s.0, s.1, 1, 1, white, (Int(t * 3) + i) % 13 == 0 ? 0.15 : s.2) }
        // The floor: each line's further away, and turned by the same amount.
        let turn = t * 0.12, (ca, sa) = (cos(turn), sin(turn))
        for y in far..<down {
            let z = 260 / Double(y - far + 1), fog = min(1, Double(y - far + 2) / 14)
            for x in stride(from: 0, to: across, by: 2) {
                let wx = Double(x - across / 2) * z / 74, u = wx * ca - z * sa, v = wx * sa + z * ca + t * 5
                let odd = (Int((u / 6).rounded(.down)) + Int((v / 6).rounded(.down))) & 1 == 0
                dot(x, y, 2, 1, odd ? Paint(0.62, 0.44, 0.28) : Paint(0.24, 0.17, 0.16), fog)
            }
        }
        // The world: a ring behind it, the ball itself, and the ring in front.
        let (mx, my, r) = (64.0, 29.0 + sin(t * 0.8) * 1.5, 14.5), lean = -0.24
        func ring(_ front: Bool) {
            for i in 0..<150 {
                let a = Double(i) / 150 * .pi * 2 + t * 0.3
                guard (sin(a) > 0) == front else { continue }
                for (k, bright) in [(1.55, 0.55), (1.72, 0.85), (1.89, 1), (2.06, 0.7)] {
                    let (ex, ey) = (cos(a) * r * k, sin(a) * r * k * 0.27)
                    let (x, y) = (mx + ex * cos(lean) - ey * sin(lean), my + ex * sin(lean) + ey * cos(lean))
                    // (Behind it is in its shadow, on the right.)
                    let l = bright * (!front && ex > 0 && ex < r * 1.5 ? 0.35 : 1.0) * (i % 5 == 0 ? 1.0 : 0.8)
                    dot(Int(x), Int(y), 1, 1, Paint(0.96 * l, 0.82 * l, 0.62 * l))
                }
            }
        }
        ring(false)
        for y in Int(my - r)...Int(my + r) {
            let dy = (Double(y) - my) / r
            guard abs(dy) < 1 else { continue }
            let half = (1 - dy * dy).squareRoot()
            for x in Int(mx - half * r)...Int(mx + half * r) {
                let dx = (Double(x) - mx) / r, dz = max(0, 1 - dx * dx - dy * dy).squareRoot()
                // In steps, as gouraud shading had it.
                let light = (max(0.07, -dx * 0.55 - dy * 0.5 + dz * 0.66) * 12).rounded() / 12
                let l = light * (0.86 + 0.14 * sin((dy * cos(0.24) + dx * 0.24) * 13 + sin(t * 0.2) * 0.6))
                dot(x, y, 1, 1, Paint(min(1, 1.08 * l), 0.80 * l, 0.52 * l))
            }
        }
        ring(true)
        // Two moons: three guesses which colours.
        for (i, away) in [(0, 40.0), (2, 52.0)] {
            let a = t * (i == 0 ? 0.55 : -0.36) + Double(i), x = Int(mx + cos(a) * away), y = Int(my + sin(a) * away * 0.24)
            let c = Look.buttons[i], w = i == 0 ? 4 : 3
            dot(x, y - 1, w, w + 2, c); dot(x - 1, y, w + 2, w, c)
            dot(x + 1, y + w - 1, w, 2, black, 0.3); dot(x, y, 1, 1, white, 0.8)
        }
        func part(_ v: Double) -> UInt32 { UInt32(min(255, max(0, v * 255))) }
        return CGImage(width: across, height: down, pixels: px.map { part($0.r) | part($0.g) << 8 | part($0.b) << 16 })
    }
}

@MainActor
private enum Art {
    private static func back(_ c: Cairo, _ w: Double, _ h: Double, _ a: Paint, _ b: Paint, _ from: Double = 0.35, _ to: Double = 0.2) {
        c.roundedRectangle(0, 0, w, h, radius: 12)
        c.clip()
        c.rectangle(0, 0, w, h)
        c.shade((0, 0), (w, h), [(a, from), (b, to)])
    }

    /// A disc, turning.
    static func disc() -> Widget {
        moving(200, 132, 30) { c, w, h, t in
            back(c, w, h, Look.green, Look.grey)
            c.save()
            c.translate(w / 2, h / 2 + 42)
            c.color(0, 0, 0, 0.35); c.circle(0, 3, radius: 98); c.fill()
            c.color(0.78, 0.78, 0.78); c.circle(0, 0, radius: 95); c.fill()
            cairo_rotate(c.context, t * 40 * .pi / 180)
            // The light on it, round and round: a wedge at a time.
            let shine: [(Paint, Double)?] = [nil, (Look.blue, 0.5), nil, (Look.yellow, 0.55), nil, (Look.green, 0.5), nil, (Paint(1, 1, 1), 0.8), nil], n = 160
            for i in 0..<n {
                let at = Double(i) / Double(n) * 8, a = shine[Int(at)], b = shine[Int(at) + 1], part = at - at.rounded(.down)
                guard let p = b ?? a else { continue }
                c.paint(p.0, p.1 * (b == nil ? 1 - part : part))
                c.move(0, 0)
                cairo_arc(c.context, 0, 0, 95, Double(i) / Double(n) * 2 * .pi, Double(i + 1) / Double(n) * 2 * .pi)
                c.fill()
            }
            c.color(0, 0, 0, 0.05)
            for i in 1..<7 { c.circle(0, 0, radius: 95 - Double(i) * 9); c.stroke(width: 1) }
            // Something printed on it, so it can be seen to turn.
            c.translate(0, -46)
            planet(c, 74, 40)
            c.translate(0, 46)
            c.color(0.62, 0.62, 0.62); c.circle(0, 0, radius: 26); c.fill()
            c.paint(Look.night); c.circle(0, 0, radius: 12); c.fill()
            c.restore()
        }
    }
    /// A sandy world with a ring, tilted: round the middle.
    private static func planet(_ c: Cairo, _ w: Double, _ h: Double) {
        let r = min(w / 4.4, h / 2.3)
        func ring(_ front: Bool) {
            c.save()
            cairo_rotate(c.context, -14 * .pi / 180)
            c.rectangle(-w, front ? 0 : -h, w * 2, h)
            c.clip()
            for (k, a) in [(2.05, 0.95), (1.62, 0.55)] {
                // (Squashed for its shape, but not for its line.)
                cairo_save(c.context)
                cairo_scale(c.context, 1, 0.27)
                c.circle(0, 0, radius: r * k)
                cairo_restore(c.context)
                c.paint(Look.sand, a)
                c.stroke(width: r * 0.2)
            }
            c.restore()
        }
        ring(false)
        c.circle(0, 0, radius: r)
        c.glow(-r * 0.4, -r * 0.45, r * 1.7, [(Paint(1, 0.90, 0.70), 1), (Paint(0.80, 0.55, 0.32), 1), (Paint(0.25, 0.15, 0.12), 1)])
        ring(true)
    }

    /// Some covers, fanned out: the user's own, or the Classics'.
    static func covers() -> Widget {
        let l = GameLibrary.shared, mine = l.games.filter { l.cover($0) != nil }.prefix(5)
        let all: [Cover.What] = mine.count >= 5 ? mine.map { .of($0) } : [6, 3, 1, 2, 17].map { .of(Classic.all[$0]) }
        return DrawingArea(width: 200, height: 132) { c, w, h in
            back(c, w, h, Look.blue, Look.night, 0.42, 0.1)
            for i in [0, 4, 1, 3, 2] {
                let place = Double(i) - 2
                c.save()
                c.translate(w / 2 + place * 42, h / 2 + 48 + abs(place) * 7)
                cairo_rotate(c.context, place * 9 * .pi / 180)
                c.translate(-42, -84)
                c.color(0, 0, 0, 0.35); c.roundedRectangle(-2, 0, 88, 88, radius: 7); c.fill()
                c.roundedRectangle(0, 0, 84, 84, radius: 5)
                c.clip()
                Cover.draw(c, all[i], 84, 84)
                c.restore()
            }
        }.canTarget(false)
    }

    /// Code scrolling past a breakpoint.
    private static let lines = ["mov.l   =ship,r4", "jsr     @r8", "mov     #0,r5", "mov.w   @(2,r4),r0", "tst     r0,r0", "bt      over", "add     r0,r1", "dt      r7", "bf/s    next", "mov.l   r1,@r9", "muls.w  r2,r3", "sts     macl,r0"]
    static func code() -> Widget {
        moving(200, 132, 4) { c, w, h, t in
            back(c, w, h, Look.blue, Look.grey)
            for row in 0..<7 {
                let i = (Int(t / 0.8) + row) % lines.count, y = h / 2 + (Double(row) - 3.5) * 18, font = "Monospace 12px"
                if row == 3 { c.paint(Look.yellow); c.rectangle(0, y, w, 18); c.fill() }
                if i == 4 { c.color(1, 0.25, 0.25); c.circle(16, y + 9, radius: 4); c.fill() }
                if row == 3 { c.color(0, 0, 0, 0.55) } else { c.color(1, 1, 1, 0.35) }
                c.text(String(format: "%08X", 0x0600_41A0 + i * 2), x: 28, y: y + 1, font: font)
                if row == 3 { c.color(0, 0, 0) } else { c.color(1, 1, 1, 0.85) }
                c.text(lines[i], x: 98, y: y + 1, font: font)
            }
        }
    }
}
