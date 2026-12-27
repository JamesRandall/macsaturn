import AppKit
import SaturnKit
import SwiftUI

/// With MACSATURN_SELFTEST set to a folder, the app goes through its own
/// windows with the programs that come with it, saves a picture of each
/// there, writes results.txt, and quits. Its settings and files are its own.
@MainActor
enum SelfTest {
    private static var lines: [String] = []
    private static var folder: URL { AppSettings.selfTestFolder! }

    private static func check(_ what: String, _ ok: Bool, _ detail: String = "") {
        lines.append("\(ok ? "pass" : "FAIL")  \(what)\(detail.isEmpty ? "" : "  (\(detail))")")
        try? lines.joined(separator: "\n").write(to: folder.appendingPathComponent("results.txt"), atomically: true, encoding: .utf8)
    }
    private static func wait(_ s: Double) async { try? await Task.sleep(for: .seconds(s)) }
    private static func until(_ s: Double, _ f: () -> Bool) async -> Bool {
        let end = Date().addingTimeInterval(s)
        while Date() < end { if f() { return true }; await wait(0.05) }
        return f()
    }
    private static func shoot(_ id: Windows.ID, as name: String? = nil) {
        guard let w = NSApp.windows.first(where: { $0.identifier?.rawValue.hasPrefix(id.rawValue) == true && $0.isVisible }), let v = w.contentView?.superview ?? w.contentView,
              let r = v.bitmapImageRepForCachingDisplay(in: v.bounds) else { return check("window \(id.rawValue)", false) }
        v.cacheDisplay(in: v.bounds, to: r)
        // Metal's picture isn't in that, so it's drawn again where it goes.
        if id == .console, Machine.shared.isOn, let tv = television(in: v), let i = Machine.shared.renderer?.image(width: Int(tv.bounds.width * 2), height: Int(tv.bounds.height * 2)) {
            NSGraphicsContext.saveGraphicsState()
            NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: r)
            var f = tv.convert(tv.safeAreaRect, to: v)
            if v.isFlipped { f.origin.y = v.bounds.height - f.maxY }
            NSGraphicsContext.current?.cgContext.draw(i, in: f)
            NSGraphicsContext.restoreGraphicsState()
        }
        try? r.representation(using: .png, properties: [:])?.write(to: folder.appendingPathComponent("\(name ?? id.rawValue).png"))
        check("window \(name ?? id.rawValue)", true, "\(Int(w.frame.width))x\(Int(w.frame.height))")
    }

    private static func television(in v: NSView) -> ConsoleMTKView? {
        v as? ConsoleMTKView ?? v.subviews.lazy.compactMap { television(in: $0) }.first
    }

    static func start() {
        Task {
            await run()
            check("finished", true)
            NSApp.terminate(nil)
        }
    }

    private static func run() async {
        await wait(1.5)
        let m = Machine.shared
        check("opens", NSApp.windows.contains { $0.isVisible }, NSApp.windows.map { "\($0.identifier?.rawValue ?? "-") \($0.isVisible)" }.joined(separator: ", "))
        shoot(.welcome)
        guard let hello = Included.all[0].url, let planet = Included.all[1].url, let game = Included.all[2].url else { return check("the programs that come with it", false) }
        Windows.open(.console)
        await wait(1)
        check("nothing's in it, and it's on", m.isOn && m.software == nil)
        await wait(1.5)
        shoot(.console, as: "console-empty")

        m.open(hello)
        check("no error opening", m.error == nil, m.error ?? "")
        check("switched on", m.isOn)
        guard let h = m.host else { return }
        let hz = Saturn.hz
        check("runs", await until(5) { Double(h.published.now) > hz })
        await wait(3)
        check("at the right speed", abs(h.published.speed - 1) < 0.05, "\(h.published.speed)")
        m.toggleSpeed()
        await wait(2)
        check("full speed is faster", h.published.speed > 2, "\(h.published.speed)")
        m.toggleSpeed()
        check("a picture", Set(h.published.picture.pixels).count > 8, "\(Set(h.published.picture.pixels).count) colours")
        check("and it's what's in the window", Set(shown()).count > 8)
        if let i = m.renderer?.image(width: 960, height: 720), let png = i.png { try? png.write(to: folder.appendingPathComponent("television.png")) }
        shoot(.console)

        // Input reaches it.
        let pads = { () async -> [JSON] in ((try? await h.answer { $0.object("hardware")["pads"] as? [JSON] }) ?? nil) ?? [] }
        _ = InputCenter.shared.key(6, down: true)
        await wait(0.2)
        var held = await pads().first?["buttons"] as? [String] ?? []
        check("a key is a button", held == ["a"], held.joined(separator: ","))
        InputCenter.shared.releaseKeys()
        AppSettings.shared.ports[0] = .analogue
        InputCenter.shared.update()
        await wait(0.2)
        let stick = await pads().first ?? [:]
        check("so can the 3D pad", stick["kind"] as? String == "analogue" && stick["sticks"] as? [Int] == [128, 128, 0, 0], "\(stick)")
        AppSettings.shared.ports[0] = .mouse
        InputCenter.shared.mouse(.mouseLeft, down: true)
        InputCenter.shared.mouseMoved(dx: 30, dy: -10)
        await wait(0.2)
        let one = await pads().first ?? [:]
        held = one["buttons"] as? [String] ?? []
        check("a mouse can be plugged in", one["kind"] as? String == "mouse" && held == ["left"], "\(one)")
        InputCenter.shared.releaseKeys()
        AppSettings.shared.ports[0] = .pad
        InputCenter.shared.update()
        // (It took the mouse for a pad, with who knows what pressed.)
        m.reload()
        await wait(3)
        let heard = (try? await h.answer { s in ((s.object("hardware")["sound"] as? JSON)?["voices"] as? [JSON] ?? []).count { $0["phase"] as? String != "off" } }) ?? 0
        check("starts again, and there's music", heard > 2 && m.isOn && m.error == nil, "\(heard) sounds")

        m.pause()
        await wait(0.1)
        let at = h.published.now
        await wait(0.3)
        check("pauses", h.published.now == at)
        m.quickSave()
        check("saves a state", FileManager.default.fileExists(atPath: m.quickURL(1).path), m.error ?? "")
        m.resume()
        await wait(1)
        m.pause()
        m.quickLoad()
        await wait(0.2)
        check("loads a state", h.published.now == at, "\(h.published.now) and \(at)")
        m.resume()
        await wait(2)
        let before = h.published.now
        m.rewind(1)
        await wait(0.1)
        check("rewinds", h.published.now < before)
        m.showingTimeline = true
        await wait(1)
        check("the timeline holds it still", m.paused)
        m.showingTimeline = false
        m.resume()

        await loadsLaterStates(h)

        m.toggleRecording()
        await wait(1.5)
        let movie = m.recording
        m.toggleRecording()
        await wait(1.5)
        let size = movie.flatMap { try? FileManager.default.attributesOfItem(atPath: $0.path)[.size] as? Int } ?? 0
        check("records a movie", size > 10_000, "\(size) bytes")
        m.screenshot()
        check("no error so far", m.error == nil, m.error ?? "")

        await debugger()

        // The windows that look inside go on to the next program too.
        for w in [Windows.ID.video, .chips, .debugger] { Windows.open(w) }
        var stuck = "", waiting = "", television = "", debugging = ""
        for i in 1...10 {
            let u = i % 2 == 1 ? planet : hello, old = m.host
            m.switchOff()
            m.open(u)
            // The last one doesn't leave anybody waiting.
            var refused = false
            Task { do { _ = try await old?.answer { $0.now } } catch { refused = true } }
            if !(await until(2) { refused }) { waiting += " \(i)" }
            if !(await until(2) { m.host != nil && VideoView.answered === m.host }) { stuck += " \(i)" }
            if !(await until(2) { m.host != nil && m.renderer?.drawn === m.host }) { television += " \(i)" }
            if !(await until(2) { m.debugger.answered === m.host }) { debugging += " \(i)" }
            await wait(0.02 * Double(i % 7))
        }
        check("the television goes on to the next program", television.isEmpty, television)
        check("a console that's been switched off says so", waiting.isEmpty, waiting)
        check("so does video memory", stuck.isEmpty, stuck)
        check("and the debugger", debugging.isEmpty, debugging)
        for w in [Windows.ID.debugger, .video, .chips] { Windows.dismiss?(id: w.rawValue) }

        m.open(planet)
        check("another program", m.isOn && m.software?.url == planet && m.error == nil, m.error ?? "")
        await wait(2.5)
        check("is what's in the window", m.host?.published.picture.pixels.isEmpty == false && m.title == "Ringrise", m.title)
        shoot(.console, as: "console-planet")
        m.toggleSpeed()
        await wait(2)
        check("both processors, at full speed", m.host?.published.speed ?? 0 > 2, "\(m.host?.published.speed ?? 0)")
        m.toggleSpeed()
        m.open(game)
        await wait(2.5)
        shoot(.console, as: "console-game")
        await saves()
        await discs(hello)

        // Closing the window switches off; and the next one's drawn.
        NSApp.windows.first { $0.identifier?.rawValue.hasPrefix(Windows.ID.console.rawValue) == true && $0.isVisible }?.performClose(nil)
        check("closing the window switches off", await until(3) { !m.isOn })
        await wait(0.5)
        m.open(hello, resume: true)
        await wait(1.5)
        check("resumes where it was", Double(m.host?.published.now ?? 0) > 10 * hz, "\(Double(m.host?.published.now ?? 0) / hz) s")
        let resumed = m.host?.published.now ?? 0
        check("and goes on from there", await until(1.5) { Double(m.host?.published.now ?? 0) > Double(resumed) + 0.5 * hz })
        check("and the window's drawn again", m.renderer?.drawn === m.host)
        // Again, with another: what's on the screen is what's in the console.
        NSApp.windows.first { $0.identifier?.rawValue.hasPrefix(Windows.ID.console.rawValue) == true && $0.isVisible }?.performClose(nil)
        _ = await until(3) { !m.isOn }
        await wait(0.5)
        m.open(planet)
        check("and with another program", await until(3) { m.host != nil && m.renderer?.drawn === m.host })
        m.open(hello)
        await wait(0.5)

        // What it won't take.
        let bad = folder.appendingPathComponent("Bad.iso")
        try? Data(count: 40_000).write(to: bad)
        m.open(bad)
        check("a file that isn't one is turned down", m.error != nil && m.software?.url == hello, m.error ?? "")
        m.error = nil

        // The library.
        let more = folder.appendingPathComponent("More")
        try? FileManager.default.createDirectory(at: more, withIntermediateDirectories: true)
        _ = try? Saturn.command("build", ["path": hello.path, "to": more.appendingPathComponent("Another Test (Europe) [!].iso").path])
        let n = await GameLibrary.shared.add([more])
        check("the library finds games in a folder", n == 1 && GameLibrary.shared.games.contains { $0.title == "Another Test" }, GameLibrary.shared.games.map(\.title).joined(separator: ", "))
        NSApp.activate()
        // (macOS adds Start Dictation, for the microphone key, and Emoji & Symbols, for the globe.)
        func plain(_ m: NSMenu) -> [String] { m.items.filter { ![Selector(("startDictation:")), #selector(NSApplication.orderFrontCharacterPalette(_:))].contains($0.action) }.flatMap { i in (i.submenu.map(plain) ?? []) + (i.keyEquivalent.isEmpty || !i.keyEquivalentModifierMask.isDisjoint(with: [.command, .function]) ? [] : [i.title]) } }
        let taken = NSApp.mainMenu.map(plain) ?? []
        check("only the debugger’s menu takes keys without Command", Set(taken).isSubset(of: ["Step Over", "Step Into", "Step Out", "Next Frame", "Step Back", "Run Backwards to Breakpoint"]), "\(taken)")
        for w in [Windows.ID.library, .agentSetup, .agentLog, .whatsNew] {
            Windows.open(w)
            await wait(1)
            shoot(w)
        }
        await tabs([GameLibraryView.Shelf.included, .classics].map { ("library \($0.rawValue)", AnyView(GameLibraryView(shelf: $0))) })
        check("no error at the end", m.error == nil, m.error ?? "")
        m.switchOff()
        check("switches off", !m.isOn)
    }

    /// Backup memory: what's saved there gets to its file, and back, and is there next time.
    private static func saves() async {
        let m = Machine.shared
        guard let h = m.host else { return }
        var bup = Data(count: 64)
        bup.replaceSubrange(0..<4, with: Data("Vmem".utf8))
        bup.replaceSubrange(16..<25, with: Data("SELFTEST1".utf8))
        bup.replaceSubrange(28..<37, with: Data("From here".utf8))
        bup[47] = 200
        bup.append(Data((0..<200).map { UInt8($0) }))
        let from = folder.appendingPathComponent("Save.bup"), file = Machine.cardFolder.appendingPathComponent(m.cardName(0))
        try? bup.write(to: from)
        try? h.ask { _ = try $0.command("import_save", ["slot": 1, "path": from.path]) }
        func names() -> [JSON] { ((try? Saturn.command("card", ["path": file.path])) as? JSON)?["saves"] as? [JSON] ?? [] }
        check("a save gets to its file", await until(3) { names().contains { $0["name"] as? String == "SELFTEST1" && $0["size"] as? Int == 200 } }, "\(file.lastPathComponent): \(names())")
        Windows.open(.cards)
        await wait(0.8)
        shoot(.cards)
        let kept = { () async -> Int? in try? await m.host?.answer { ($0.object("card", ["slot": 1])["saves"] as? [JSON])?.count ?? 0 } }
        AppSettings.shared.cartridge = "backup"
        m.hardwareChanged()
        await wait(1)
        check("changing the cartridge leaves the game in", m.software != nil && m.isOn && m.error == nil, m.error ?? "")
        check("and what's saved", await kept() == 1)
        shoot(.cards, as: "cards-cartridge")
        AppSettings.shared.cartridge = "ram4"
        m.hardwareChanged()
        Windows.dismiss?(id: Windows.ID.cards.rawValue)
    }

    /// A disc, made here from a program.
    private static func discs(_ source: URL) async {
        let m = Machine.shared, disc = folder.appendingPathComponent("Homemade (Disc 1).iso"), other = folder.appendingPathComponent("Homemade (Disc 2).iso")
        for u in [disc, other] { _ = try? Saturn.command("build", ["path": source.path, "to": u.path]) }
        m.open(disc)
        check("a disc goes in", m.disc?.url == disc && m.error == nil, m.error ?? "")
        check("its drive is busy", await until(3) { m.driveBusy })
        await wait(3.5)
        check("and it starts", Set(shown()).count > 8 && !m.crashed, "\(Set(shown()).count) colours")
        shoot(.console, as: "console-disc")
        Windows.open(.disc)
        await wait(0.8)
        shoot(.disc)
        Windows.dismiss?(id: Windows.ID.disc.rawValue)
        check("the other disc’s offered", m.otherDiscs.contains(other), "\(m.otherDiscs.map(\.lastPathComponent))")
        let then = m.host?.published.now ?? 0
        m.swapDisc(other)
        await wait(0.5)
        check("and swapped, without starting again", m.disc?.url == other && m.host?.published.now ?? 0 > then && m.error == nil, m.error ?? "")
        m.eject()
        await wait(0.3)
        check("and comes out", m.disc == nil && m.isOn)
    }

    /// A state from further on is somewhere to go at once, not time to wait for.
    private static func loadsLaterStates(_ h: EmulatorHost) async {
        let hz = UInt64(Saturn.hz)
        guard let (late, then) = try? h.ask({ s -> (Data, UInt64) in
            let early = s.saveState(), end = s.now + 5 * hz
            while s.now < end { _ = s.run(clocks: hz / 50) }
            let late = (s.saveState(), s.now)
            try s.loadState(early)
            return late
        }) else { return check("keeps a state from further on", false) }
        await wait(0.3)
        try? h.ask { try $0.loadState(late) }
        check("goes on at once from a later state", await until(1) { h.published.now > then + hz / 5 }, "\((Double(h.published.now) - Double(then)) / Double(hz)) s on")
    }

    /// The window's picture, small.
    private static func shown() -> [UInt32] {
        guard let d = Machine.shared.renderer?.image(width: 320, height: 240)?.dataProvider?.data as Data? else { return [] }
        return d.withUnsafeBytes { Array($0.bindMemory(to: UInt32.self)) }
    }

    private static func press(_ code: UInt16, _ character: Int, shift: Bool = false, in id: Windows.ID) {
        guard let w = NSApp.windows.first(where: { $0.identifier?.rawValue.hasPrefix(id.rawValue) == true && $0.isVisible }) else { return check("there's a window for the key", false, id.rawValue) }
        if !w.isKeyWindow { w.makeKeyAndOrderFront(nil) }
        let c = String(UnicodeScalar(UInt32(character))!)
        if let e = NSEvent.keyEvent(with: .keyDown, location: .zero, modifierFlags: shift ? [.function, .shift] : .function, timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: w.windowNumber, context: nil, characters: c, charactersIgnoringModifiers: c, isARepeat: false, keyCode: code) { NSApp.postEvent(e, atStart: false) }
    }

    private static func debugger() async {
        let m = Machine.shared, d = m.debugger
        Windows.open(.debugger)
        await wait(1)
        m.pause()
        await wait(0.4)
        // (Out of the BIOS, if an interrupt had it there.)
        if d.pc < 0x0600_0000 {
            d.run("add_breakpoint", ["kind": "scanline", "address": 100])
            m.resume()
            _ = await until(2) { m.paused && d.pc >= 0x0600_0000 }
            d.run("delete_breakpoint", ["all": true])
            await wait(0.3)
        }
        let pc = d.pc
        check("the debugger has code", d.lines.count > 10 && d.lines.contains { $0.current }, "\(d.lines.count) lines")
        check("with its source", d.lines.contains { $0.file?.hasSuffix(".s") == true })
        check("and registers", d.main.count == 23, "\(d.main.count) \(d.flags)")
        d.step("into")
        check("steps", await until(2) { m.paused && d.pc != pc }, hexa(d.pc))
        let next = d.pc
        await wait(0.3)
        d.goBack("back")
        check("steps back", await until(2) { d.pc == pc }, "\(hexa(d.pc)) and \(hexa(pc))")
        await wait(0.3)
        // By their keys, which only differ by Shift. (Menus are off, and so are their keys, unless the app can come to the front: not with the screen locked.)
        NSApp.activate()
        await wait(0.3)
        // (In a loop of two instructions the one before is the one after. The clock only moves every few, so it can't tell
        // them apart: so it's first moved on to where they're different.)
        var here = pc, after = next, differ = false
        for _ in 0..<8 where !differ {
            d.goBack("back"); await wait(0.3)
            let before = d.pc
            d.step("into"); await wait(0.3)
            here = d.pc
            d.step("into"); await wait(0.3)
            after = d.pc
            differ = before != after && here != after
            if differ { d.goBack("back"); await wait(0.3) }
        }
        check("there's somewhere to try the keys", differ && d.pc == here, "\(hexa(here)) and \(hexa(after))")
        press(98, NSF7FunctionKey, in: .debugger)
        check("F7 steps into", await until(2) { m.paused && d.pc == after }, "\(hexa(d.pc)) and \(hexa(after)), \(NSApp.isActive ? "in front" : "not in front")")
        await wait(0.3)
        press(98, NSF7FunctionKey, shift: true, in: .debugger)
        check("and ⇧F7 back", await until(2) { m.paused && d.pc == here }, "\(hexa(d.pc)) and \(hexa(here))")
        await wait(0.3)
        shoot(.debugger, as: "debugger-source")
        d.run("add_breakpoint", ["kind": "interrupt", "source": "vblank-in"])
        m.resume()
        check("stops at a breakpoint", await until(2) { m.paused && m.stopReason != nil && d.breakpoints.first?.hits ?? 0 > 0 }, m.stopReason ?? "")
        await wait(0.4)
        shoot(.debugger)
        d.run("delete_breakpoint", ["all": true])
        for s in DebuggerModel.spaces where s.id != "cartridge" || AppSettings.shared.cartridge != "none" {
            d.space = s.id
            check("memory: \(s.name)", await until(1) { !d.memory.isEmpty })
        }
        d.space = "cpu"
        d.processor = .slave
        await wait(0.4)
        shoot(.debugger, as: "debugger-slave")
        d.processor = .sound
        check("the sound processor's code", await until(2) { d.lines.contains { $0.current } })
        await wait(0.4)
        shoot(.debugger, as: "debugger-sound")
        d.processor = .dsp
        check("the DSP's", await until(2) { !d.lines.isEmpty })
        await wait(0.4)
        shoot(.debugger, as: "debugger-dsp")
        d.processor = .master
        await wait(0.4)
        check("no debugger errors", d.error == nil, d.error ?? "")
        m.resume()
        for w in [Windows.ID.video, .chips] {
            Windows.open(w)
            await wait(1.2)
            shoot(w)
        }
        // The other tabs, in windows of their own.
        await tabs(VideoView.Tab.allCases.map { ("video \($0.rawValue)", AnyView(VideoView(tab: $0))) } + ChipsWindow.Tab.allCases.map { ("hardware \($0.rawValue)", AnyView(ChipsWindow(tab: $0))) })
        let colours = { Set(m.host?.published.picture.pixels ?? []).count }, all = colours()
        await tabs([("settings", AnyView(SettingsView())), ("settings Picture", AnyView(PictureSettings())), ("settings Controllers", AnyView(ControllerSettings())), ("settings BIOS", AnyView(BIOSView()))])
        m.hide(layers: 127)
        await wait(0.3)
        let few = colours()
        check("layers can be hidden", few < all, "\(all) colours, then \(few)")
        m.hide(layers: 0)
        for w in [Windows.ID.debugger, .video, .chips] { Windows.dismiss?(id: w.rawValue) }
        await wait(0.3)
    }

    private static func tabs(_ l: [(String, AnyView)]) async {
        for (name, view) in l {
            let w = NSWindow(contentRect: NSRect(x: 80, y: 80, width: 1040, height: 700), styleMask: [.titled], backing: .buffered, defer: false)
            w.isReleasedWhenClosed = false
            w.contentView = NSHostingView(rootView: view.frame(width: 1040, height: 700).background(Color(nsColor: .windowBackgroundColor)))
            w.orderFront(nil)
            await wait(0.8)
            if let v = w.contentView, let r = v.bitmapImageRepForCachingDisplay(in: v.bounds) {
                v.cacheDisplay(in: v.bounds, to: r)
                try? r.representation(using: .png, properties: [:])?.write(to: folder.appendingPathComponent("\(name).png"))
            }
            w.close()
        }
    }
}
