import SwiftUI

/// The first thing MacSaturn shows (unless Settings says otherwise): its
/// three parts, the console, the Game Library and the debugger, and things
/// worth trying.
struct WelcomeScreen: View {
    static let title = "Welcome to MacSaturn"
    @AppStorage(LaunchScreen.key, store: AppSettings.store) private var launch = LaunchScreen.preference
    @State private var library = GameLibrary.shared
    @State private var unseen = WhatsNew.unseen

    var body: some View {
        VStack(alignment: .leading, spacing: 26) {
            hero
            HStack(alignment: .top, spacing: 18) { consoleCard; gamesCard; debugCard }
                .fixedSize(horizontal: false, vertical: true)
            explore
            footer
        }
        .padding(.horizontal, 36).padding(.top, 30).padding(.bottom, 22)
        .frame(width: 1060)
        .background(HomeBackground())
        .preferredColorScheme(.dark)
        .dropDestination(for: URL.self) { urls, _ in
            guard let u = urls.first(where: Machine.canOpen) else { return false }
            go { Machine.shared.open(u) }
            return true
        }
    }

    private func go(_ action: () -> Void) {
        action()
        Windows.dismiss?(id: Windows.ID.welcome.rawValue)
    }

    // MARK: Hero

    private var hero: some View {
        HStack(alignment: .center, spacing: 32) {
            VStack(alignment: .leading, spacing: 12) {
                Text("Welcome to").font(.title2.weight(.medium)).foregroundStyle(.secondary)
                Text("MacSaturn")
                    .font(.system(size: 64, weight: .heavy, design: .rounded))
                    .foregroundStyle(LinearGradient(colors: [.white, Color(white: 0.78)], startPoint: .top, endPoint: .bottom))
                Text("The Sega Saturn, on your Mac. Put a disc in and play, look through your library, or take the whole machine apart while it runs.")
                    .font(.title3).foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
                    .frame(maxWidth: 470, alignment: .leading)
                ButtonRow().padding(.top, 4)
            }
            Spacer(minLength: 0)
            RingScreen().frame(width: 400, height: 250)
        }
    }

    // MARK: The three parts

    private var consoleCard: some View {
        WelcomeCard(colour: Theme.green, symbol: "opticaldisc", title: "The Console",
                    blurb: "Japanese, American or European, whichever the disc wants. It starts with MacSaturn’s own free BIOS, or yours. Plug in a controller, or play from the keyboard. Rewind when it goes wrong.") {
            DiscArt()
        } actions: {
            if let g = library.recent.first {
                Button { go { Machine.shared.open(g.url, resume: Machine.shared.hasResume(g.url)) } } label: {
                    Label("Continue \(g.title)", systemImage: "play.fill").lineLimit(1).frame(maxWidth: .infinity)
                }
                .buttonStyle(.bordered).controlSize(.large)
                .help("Pick up where you left off")
            }
            Button { if let u = Included.all[0].url { go { Machine.shared.open(u) } } } label: { Label("Try a Demo", systemImage: "sparkles.tv").frame(maxWidth: .infinity) }
                .buttonStyle(.bordered).controlSize(.large)
                .help("One of the programs that come with MacSaturn")
            Button { let m = Machine.shared; m.openDisc(); if m.isOn { go {} } } label: { Label("Open a Disc…", systemImage: "opticaldisc").frame(maxWidth: .infinity) }
                .buttonStyle(.borderedProminent).tint(Theme.green).controlSize(.large)
                .help("CUE and BIN, CHD, ISO, CCD or MDS, zipped or not. Or an ELF, or SH-2 source")
        }
    }

    private var gamesCard: some View {
        WelcomeCard(colour: Theme.yellow, symbol: "books.vertical", title: "Game Library",
                    blurb: "Drag in your disc images, or a whole folder of them, and they’re sorted, named and ready. With the Saturn Classics, a Top 25 to look out on your shelves.") {
            CoverFan()
        } actions: {
            Button { go { Windows.open(.library) } } label: { Label("Browse Games", systemImage: "gamecontroller").frame(maxWidth: .infinity) }
                .buttonStyle(.borderedProminent).tint(Theme.yellow.mix(with: .black, by: 0.35)).controlSize(.large)
        }
    }

    private var debugCard: some View {
        WelcomeCard(colour: Theme.blue, symbol: "ladybug", title: "The Debugger",
                    blurb: "Step forwards, or backwards. Watch memory, look inside video memory, follow either processor, silence a sound, hide a layer, and see which routine is eating the frame.") {
            CodeArt()
        } actions: {
            Button { go { Windows.open(.console); Windows.open(.video) } } label: { Label("Look at Video Memory", systemImage: "square.grid.3x3.square").frame(maxWidth: .infinity) }
                .buttonStyle(.bordered).controlSize(.large)
            Button { go { Windows.open(.console); Windows.open(.debugger) } } label: { Label("Open the Debugger", systemImage: "hammer").frame(maxWidth: .infinity) }
                .buttonStyle(.borderedProminent).tint(Theme.blue).controlSize(.large)
        }
    }

    // MARK: Explore

    private var explore: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text("Things to Try").font(.headline).foregroundStyle(.secondary)
            HStack(spacing: 12) {
                ExploreTile(symbol: "brain", colour: Theme.blue, title: "Let an AI drive", detail: "Connect an agent with MCP") { Windows.open(.agentSetup) }
                ExploreTile(symbol: "circle.dotted.circle", colour: Theme.sand, title: "Go round a planet", detail: "Both processors, flat out") { if let u = Included.all[1].url { go { Machine.shared.open(u) } } }
                ExploreTile(symbol: "hammer", colour: Theme.green, title: "Write something", detail: "Open SH-2 source, and it runs") {
                    if let u = Included.all[2].url { go { Machine.shared.open(u); Windows.open(.debugger) } }
                }
                ExploreTile(symbol: "gift", colour: Theme.yellow, title: "What’s new in \(WhatsNew.version)", detail: "Everything in this version", badge: unseen ? "New" : nil) {
                    unseen = false
                    Windows.open(.whatsNew)
                }
            }
        }
    }

    private var footer: some View {
        HStack(spacing: 10) {
            Text("When MacSaturn opens, show").foregroundStyle(.secondary)
            Picker("When MacSaturn opens, show", selection: $launch) { ForEach(LaunchScreen.allCases) { Text($0.title).tag($0) } }.labelsHidden().fixedSize()
            Spacer()
            Text("Window ▸ Welcome to MacSaturn brings this back.").font(.callout).foregroundStyle(.tertiary)
        }
    }
}

// MARK: - Pieces

private struct WelcomeCard<Art: View, Actions: View>: View {
    let colour: Color
    let symbol: String
    var fallback: String?
    let title: String
    let blurb: String
    @ViewBuilder var art: Art
    @ViewBuilder var actions: Actions
    @State private var hovering = false

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            art.frame(height: 132).frame(maxWidth: .infinity).clipShape(RoundedRectangle(cornerRadius: 12))
            HStack(spacing: 8) {
                Image(systemName: NSImage(systemSymbolName: symbol, accessibilityDescription: nil) == nil ? fallback ?? "square" : symbol).foregroundStyle(colour)
                Text(title).font(.title2.weight(.bold))
            }
            Text(blurb).font(.callout).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
            Spacer(minLength: 0)
            VStack(spacing: 8) { actions }
        }
        .padding(16)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .background { RoundedRectangle(cornerRadius: 18).fill(.white.opacity(hovering ? 0.085 : 0.055)) }
        .overlay {
            RoundedRectangle(cornerRadius: 18)
                .strokeBorder(LinearGradient(colors: [colour.opacity(hovering ? 0.9 : 0.45), .white.opacity(0.06)], startPoint: .top, endPoint: .bottom), lineWidth: 1.5)
        }
        .shadow(color: colour.opacity(hovering ? 0.35 : 0), radius: 22)
        .scaleEffect(hovering ? 1.012 : 1)
        .animation(.snappy(duration: 0.2), value: hovering)
        .onHover { hovering = $0 }
    }
}

private struct ExploreTile: View {
    let symbol: String, colour: Color, title: String, detail: String
    var badge: String?
    let action: () -> Void
    @State private var hovering = false

    var body: some View {
        Button(action: action) {
            HStack(spacing: 12) {
                Image(systemName: symbol).font(.title2).foregroundStyle(colour).frame(width: 30)
                VStack(alignment: .leading, spacing: 2) {
                    Text(title).font(.callout.weight(.semibold)).lineLimit(1)
                    Text(detail).font(.caption).foregroundStyle(.secondary).lineLimit(1)
                }
                Spacer(minLength: 0)
                if let badge { Text(badge).font(.caption.weight(.bold)).padding(.horizontal, 7).padding(.vertical, 3).background(colour, in: Capsule()) }
            }
            .padding(12)
            .frame(maxWidth: .infinity)
            .background(.white.opacity(hovering ? 0.09 : 0.05), in: RoundedRectangle(cornerRadius: 12))
            .overlay { RoundedRectangle(cornerRadius: 12).strokeBorder(colour.opacity(hovering ? 0.7 : 0), lineWidth: 1.5) }
            .contentShape(RoundedRectangle(cornerRadius: 12))
        }
        .buttonStyle(.plain)
        .onHover { hovering = $0 }
        .animation(.snappy(duration: 0.15), value: hovering)
    }
}

private struct HomeBackground: View {
    var body: some View {
        ZStack {
            Theme.night
            RadialGradient(colors: [Theme.sand.opacity(0.20), .clear], center: UnitPoint(x: 0.92, y: 0.05), startRadius: 0, endRadius: 560)
            RadialGradient(colors: [Theme.grey.opacity(0.75), .clear], center: UnitPoint(x: 0.05, y: 0), startRadius: 0, endRadius: 620)
            RadialGradient(colors: [Theme.blue.opacity(0.10), .clear], center: UnitPoint(x: 0.5, y: 1.1), startRadius: 0, endRadius: 600)
        }
        .ignoresSafeArea()
    }
}

/// The pad's bottom row, in the colours it had outside America.
struct ButtonRow: View {
    var size = 20.0
    var body: some View {
        HStack(spacing: size * 0.5) {
            ForEach(Array(["A", "B", "C"].enumerated()), id: \.offset) { i, l in
                Circle().fill(RadialGradient(colors: [Theme.buttons[i], Theme.buttons[i].mix(with: .black, by: 0.45)], center: UnitPoint(x: 0.35, y: 0.25), startRadius: 0, endRadius: size * 1.2))
                    .frame(width: size * 1.35, height: size * 1.35)
                    .overlay { Text(l).font(.system(size: size * 0.7, weight: .heavy, design: .rounded)).foregroundStyle(.white.opacity(0.95)) }
                    .offset(y: Double(1 - i) * size * 0.16)
            }
        }
        .accessibilityHidden(true)
    }
}

/// A disc, turning.
private struct DiscArt: View {
    var body: some View {
        TimelineView(.animation(minimumInterval: 1 / 30)) { c in
            let t = c.date.timeIntervalSinceReferenceDate.truncatingRemainder(dividingBy: 3600)
            ZStack {
                LinearGradient(colors: [Theme.green.opacity(0.35), Theme.grey.opacity(0.2)], startPoint: .topLeading, endPoint: .bottomTrailing)
                ZStack {
                    Circle().fill(Color(white: 0.78))
                    Circle().fill(AngularGradient(colors: [.clear, Theme.blue.opacity(0.5), .clear, Theme.yellow.opacity(0.55), .clear, Theme.green.opacity(0.5), .clear, .white.opacity(0.8), .clear], center: .center)).rotationEffect(.degrees(t * 40))
                    ForEach(1..<7) { i in Circle().strokeBorder(.black.opacity(0.05), lineWidth: 1).padding(Double(i) * 9) }
                    // Something printed on it, so it can be seen to turn.
                    RingedPlanet().frame(width: 74, height: 40).offset(y: -46).rotationEffect(.degrees(t * 40))
                    Circle().fill(Color(white: 0.62)).frame(width: 52, height: 52)
                    Circle().fill(Theme.night).frame(width: 24, height: 24)
                }
                .frame(width: 190, height: 190)
                .shadow(color: .black.opacity(0.5), radius: 10, y: 4)
                .offset(y: 42)
            }
        }
        .accessibilityHidden(true)
    }
}

/// A sandy world with a ring, tilted.
struct RingedPlanet: View {
    var body: some View {
        Canvas { g, size in
            let r = min(size.width / 4.4, size.height / 2.3), m = CGPoint(x: size.width / 2, y: size.height / 2)
            func ring(_ front: Bool) {
                g.drawLayer { l in
                    l.translateBy(x: m.x, y: m.y)
                    l.rotate(by: .degrees(-14))
                    l.clip(to: Path(CGRect(x: -size.width, y: front ? 0 : -size.height, width: size.width * 2, height: size.height)))
                    for (k, a) in [(2.05, 0.95), (1.62, 0.55)] { l.stroke(Path(ellipseIn: CGRect(x: -r * k, y: -r * k * 0.27, width: r * k * 2, height: r * k * 0.54)), with: .color(Theme.sand.opacity(a)), lineWidth: r * 0.2) }
                }
            }
            ring(false)
            g.fill(Path(ellipseIn: CGRect(x: m.x - r, y: m.y - r, width: r * 2, height: r * 2)),
                   with: .radialGradient(Gradient(colors: [Color(red: 1, green: 0.90, blue: 0.70), Color(red: 0.80, green: 0.55, blue: 0.32), Color(red: 0.25, green: 0.15, blue: 0.12)]), center: CGPoint(x: m.x - r * 0.4, y: m.y - r * 0.45), startRadius: 0, endRadius: r * 1.7))
            ring(true)
        }
        .accessibilityHidden(true)
    }
}

/// Some covers, fanned out: the user's own, or the Classics'.
private struct CoverFan: View {
    @State private var library = GameLibrary.shared
    var body: some View {
        ZStack {
            LinearGradient(colors: [Theme.blue.opacity(0.42), Theme.night.opacity(0.1)], startPoint: .topLeading, endPoint: .bottomTrailing)
            let mine = library.games.filter { library.cover($0) != nil }.prefix(5)
            ForEach(0..<5) { i in
                let place = Double(i) - 2
                Group {
                    if mine.count >= 5 { CoverView(game: mine[i]) } else { DrawnCover(classic: Classic.all[[6, 3, 1, 2, 17][i]]) }
                }
                .frame(width: 84, height: 84)
                .clipShape(RoundedRectangle(cornerRadius: 5))
                .shadow(color: .black.opacity(0.5), radius: 6, y: 3)
                .rotationEffect(.degrees(place * 9), anchor: .bottom)
                .offset(x: place * 42, y: abs(place) * 7 + 6)
                .zIndex(-abs(place))
            }
        }
        .accessibilityHidden(true)
    }
}

/// Code scrolling past a breakpoint.
private struct CodeArt: View {
    static let code = ["mov.l   =ship,r4", "jsr     @r8", "mov     #0,r5", "mov.w   @(2,r4),r0", "tst     r0,r0", "bt      over", "add     r0,r1", "dt      r7", "bf/s    next", "mov.l   r1,@r9", "muls.w  r2,r3", "sts     macl,r0"]
    var body: some View {
        TimelineView(.periodic(from: .now, by: 0.8)) { c in
            let n = Int(c.date.timeIntervalSinceReferenceDate / 0.8)
            ZStack(alignment: .leading) {
                LinearGradient(colors: [Theme.blue.opacity(0.35), Theme.grey.opacity(0.2)], startPoint: .topLeading, endPoint: .bottomTrailing)
                VStack(alignment: .leading, spacing: 2) {
                    ForEach(0..<7) { row in
                        let i = (n + row) % Self.code.count
                        HStack(spacing: 8) {
                            Circle().fill(i == 4 ? Color.red : .clear).frame(width: 8, height: 8)
                            Text(String(format: "%08X", 0x0600_41A0 + i * 2)).foregroundStyle(.white.opacity(0.35))
                            Text(Self.code[i]).foregroundStyle(row == 3 ? Color.black : .white.opacity(0.85)).lineLimit(1)
                            Spacer(minLength: 0)
                        }
                        .padding(.horizontal, 12)
                        .background(row == 3 ? Theme.yellow : .clear)
                    }
                }
                .font(.system(size: 11.5, weight: .medium, design: .monospaced))
            }
        }
        .accessibilityHidden(true)
    }
}

/// What the console was good at: a floor that turns and goes on for ever,
/// and things of many sides, shaded, in front of it.
struct RingScreen: View {
    private static let across = 128
    private static let stars: [(Int, Int, Double)] = (0..<54).map { i in ((i * i * 37 + i * 53 + 13) % across, (i * i * 13 + i * 23 + 7) % 46, 0.3 + 0.6 * Double(i % 4) / 3) }

    var body: some View {
        TimelineView(.animation(minimumInterval: 1 / 30)) { c in
            let t = c.date.timeIntervalSinceReferenceDate.truncatingRemainder(dividingBy: 3600)
            Canvas { g, size in
                let across = Self.across, px = size.width / Double(across), down = Int(size.height / px) + 1, far = 47
                func dot(_ x: Int, _ y: Int, _ w: Int, _ h: Int, _ c: Color) { g.fill(Path(CGRect(x: Double(x) * px, y: Double(y) * px, width: Double(w) * px + 0.5, height: Double(h) * px + 0.5)), with: .color(c)) }
                for y in stride(from: 0, to: far, by: 3) { let f = Double(y) / Double(far); dot(0, y, across, 3, Color(red: 0.03 + f * f * 0.24, green: 0.035 + f * f * 0.13, blue: 0.09 + f * 0.13)) }
                for (i, s) in Self.stars.enumerated() { dot(s.0, s.1, 1, 1, .white.opacity((Int(t * 3) + i) % 13 == 0 ? 0.15 : s.2)) }
                // The floor: each line's further away, and turned by the same amount.
                let turn = t * 0.12, (ca, sa) = (cos(turn), sin(turn))
                for y in far..<down {
                    let z = 260 / Double(y - far + 1), fog = min(1, Double(y - far + 2) / 14)
                    for x in stride(from: 0, to: across, by: 2) {
                        let wx = Double(x - across / 2) * z / 74, u = wx * ca - z * sa, v = wx * sa + z * ca + t * 5
                        let odd = (Int((u / 6).rounded(.down)) + Int((v / 6).rounded(.down))) & 1 == 0
                        dot(x, y, 2, 1, (odd ? Color(red: 0.62, green: 0.44, blue: 0.28) : Color(red: 0.24, green: 0.17, blue: 0.16)).opacity(fog))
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
                            let dark = !front && ex > 0 && ex < r * 1.5 ? 0.35 : 1.0, sparkle = i % 5 == 0 ? 1.0 : 0.8
                            dot(Int(x), Int(y), 1, 1, Color(red: 0.96 * bright * dark * sparkle, green: 0.82 * bright * dark * sparkle, blue: 0.62 * bright * dark * sparkle))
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
                        let band = 0.86 + 0.14 * sin((dy * cos(0.24) + dx * 0.24) * 13 + sin(t * 0.2) * 0.6)
                        dot(x, y, 1, 1, Color(red: min(1, 1.08 * light * band), green: 0.80 * light * band, blue: 0.52 * light * band))
                    }
                }
                ring(true)
                // Two moons: three guesses which colours.
                for (i, away) in [(0, 40.0), (2, 52.0)] {
                    let a = t * (i == 0 ? 0.55 : -0.36) + Double(i), x = Int(mx + cos(a) * away), y = Int(my + sin(a) * away * 0.24)
                    let c = Theme.buttons[i], w = i == 0 ? 4 : 3
                    dot(x, y - 1, w, w + 2, c); dot(x - 1, y, w + 2, w, c)
                    dot(x + 1, y + w - 1, w, 2, .black.opacity(0.3)); dot(x, y, 1, 1, .white.opacity(0.8))
                }
                var y = 0.0
                while y < size.height { g.fill(Path(CGRect(x: 0, y: y, width: size.width, height: 1)), with: .color(.black.opacity(0.16))); y += 3 }
            }
        }
        .clipShape(RoundedRectangle(cornerRadius: 14))
        .overlay { RoundedRectangle(cornerRadius: 14).strokeBorder(.white.opacity(0.14), lineWidth: 1) }
        .padding(10)
        .background(RoundedRectangle(cornerRadius: 20).fill(Color(white: 0.09)).shadow(color: .black.opacity(0.6), radius: 18, y: 8))
        .shadow(color: Theme.sand.opacity(0.28), radius: 30)
        .accessibilityElement()
        .accessibilityLabel("A world with rings and two moons, over a floor that turns")
    }
}

/// What MacSaturn shows when it opens.
enum LaunchScreen: String, CaseIterable, Identifiable {
    case welcome, console, library
    var id: String { rawValue }
    static let key = "launchScreen"
    var title: String {
        switch self {
        case .welcome: "The Welcome Screen"
        case .console: "The Console"
        case .library: "The Game Library"
        }
    }
    static var preference: LaunchScreen { AppSettings.store.string(forKey: key).flatMap(LaunchScreen.init) ?? .welcome }
    nonisolated static let atLaunch: LaunchScreen = AppSettings.store.string(forKey: key).flatMap(LaunchScreen.init) ?? .welcome
}

/// With the welcome screen as the opening screen, MacSaturn's a place to
/// come back to: closing the last other window brings it back, and closing
/// that quits.
@MainActor
enum WelcomeReturn {
    static func start() {
        NotificationCenter.default.addObserver(forName: NSWindow.willCloseNotification, object: nil, queue: .main) { note in
            let title = (note.object as? NSWindow)?.title
            MainActor.assumeIsolated {
                guard LaunchScreen.preference == .welcome, !AppSettings.isSelfTest else { return }
                Task { @MainActor in
                    try? await Task.sleep(for: .milliseconds(400))
                    guard !NSApp.windows.contains(where: { $0.isVisible && !($0 is NSPanel) && $0.styleMask.contains(.titled) }) else { return }
                    if title == WelcomeScreen.title { NSApp.terminate(nil) } else { Windows.open(.welcome) }
                }
            }
        }
    }
}
