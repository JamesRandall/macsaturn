import AppKit
import SaturnAgent
import SaturnKit
import SwiftUI
import UniformTypeIdentifiers

/// The console in the window: what the menus, toolbar, library and agents
/// all work.
@MainActor @Observable
final class Machine {
    static let shared = Machine()

    /// The disc in the drive, or a program that's run without one.
    struct Software: Equatable {
        var url: URL
        var isProgram = false
        var serial = "", region = ""
        /// It's assembled each time it's opened.
        var isSource: Bool { Machine.sourceTypes.contains(url.pathExtension.lowercased()) }
        /// What saves and states are filed under.
        var key: String { Machine.key(url, serial) }
    }
    /// A game's discs share its serial's first part: one game's saves shouldn't be another's, but its second disc's are the same.
    nonisolated static func key(_ u: URL, _ serial: String) -> String {
        (serial.isEmpty ? u.deletingPathExtension().lastPathComponent : serial).components(separatedBy: CharacterSet(charactersIn: "/:")).joined(separator: "-")
    }

    @ObservationIgnored private(set) var host: EmulatorHost?
    @ObservationIgnored var renderer: Renderer?
    private(set) var software: Software?
    var disc: Software? { software?.isProgram == false ? software : nil }
    private(set) var isOn = false
    private(set) var biosName = ""
    private(set) var paused = false
    private(set) var fullSpeed = false
    /// Why the debugger stopped it, while it's stopped.
    private(set) var stopReason: String?
    private(set) var stopNumber = 0
    private(set) var recording: URL?
    @ObservationIgnored private var recorder: VideoRecorder?
    var error: String?
    /// A passing message over the picture.
    private(set) var notice: String?
    var showingTimeline = false
    private(set) var driveBusy = false
    private(set) var cardBusy = [false, false]
    private(set) var crashed = false
    private(set) var speed = 0.0
    private(set) var hiddenLayers = 0
    private(set) var mutedVoices = 0
    private(set) var cdMuted = false
    @ObservationIgnored private var cardFiles: [URL?] = [nil, nil]
    @ObservationIgnored private var timer: Timer?
    @ObservationIgnored private var pausedByBackground = false
    @ObservationIgnored let debugger = DebuggerModel()

    nonisolated static let discTypes = ["cue", "chd", "iso", "ccd", "mds", "bin", "img", "mdf", "zip"]
    nonisolated static let sourceTypes = ["s", "asm", "src", "sh2"]
    nonisolated static let programTypes = sourceTypes + ["elf"]
    nonisolated static let stateType = "macsaturnstate"
    nonisolated static func canOpen(_ u: URL) -> Bool { (discTypes + programTypes + [stateType]).contains(u.pathExtension.lowercased()) }

    var title: String { software.map { GameLibrary.shared.title(for: $0.url) } ?? "MacSaturn" }

    // MARK: On and off

    /// Switches it on, if it isn't. With nothing in, there's its start screen.
    @discardableResult
    func switchOn() -> EmulatorHost? {
        if let host { return host }
        do {
            let saturn = try Saturn(bios: AppSettings.shared.biosData())
            biosName = saturn.object("status")["bios"] as? String ?? ""
            try saturn.command("options", options)
            let h = EmulatorHost(saturn: saturn)
            h.onStop = { r, agent in Task { @MainActor in Machine.shared.stopped(r, byAgent: agent) } }
            h.onCardWritten = { slot in Task { @MainActor in Machine.shared.saveCard(slot) } }
            host = h
            isOn = true
            consoles += 1
            (paused, stopReason, crashed, hiddenLayers, mutedVoices, cdMuted) = (false, nil, false, 0, 0, false)
            insertCards()
            h.send { _ = try? $0.command("power_cycle") }
            h.isUnlimited = fullSpeed
            applyVolume()
            InputCenter.shared.attach(h)
            timer = Timer.scheduledTimer(withTimeInterval: 0.1, repeats: true) { _ in MainActor.assumeIsolated { Machine.shared.tick() } }
            return h
        } catch {
            self.error = error.localizedDescription
            return nil
        }
    }

    /// Puts a disc in, or a program, and starts it; or only swaps the disc.
    @discardableResult
    func start(_ u: URL, restart: Bool = true) throws -> Any {
        if restart { saveResume() }
        guard let h = switchOn() else { throw SaturnError(error ?? "The console couldn’t start.") }
        let isProgram = try Saturn.command("kind", ["path": u.path]) as? String == "program"
        guard restart || !isProgram else { throw SaturnError("“\(u.lastPathComponent)” isn’t a disc.") }
        var s = Software(url: u, isProgram: isProgram)
        if !isProgram {
            let d = try Saturn.command("disc", ["path": u.path]) as? JSON ?? [:]
            (s.serial, s.region) = (d["serial"] as? String ?? "", d["region"] as? String ?? "")
        }
        // (What's been saved is in place before the game looks.)
        let was = software
        if restart { keepCards(); software = s; insertCards() }
        let r: Any
        do {
            r = try h.ask { try $0.command(isProgram ? "load_program" : "insert_disc", ["path": u.path, "restart": restart]) }
        } catch {
            if restart { software = was; insertCards() }
            throw error
        }
        if restart || software?.isProgram != true { software = s }
        if !isProgram || !Included.all.contains(where: { $0.url?.path == u.path }) { NSDocumentController.shared.noteNewRecentDocumentURL(u) }
        GameLibrary.shared.played(u)
        AppSettings.shared.remember(u)
        if restart { crashed = false; resume() }
        debugger.changed(follow: true)
        return r
    }

    /// The window's closed: remembers where the game was, and switches off.
    func switchOff() {
        guard let h = host else { return }
        saveResume()
        if recording != nil { toggleRecording() }
        h.isPaused = true
        keepCards()
        h.shutDown()
        timer?.invalidate()
        host = nil
        cardFiles = [nil, nil]
        InputCenter.shared.attach(nil)
        (isOn, software, stopReason, notice, paused, driveBusy, cardBusy) = (false, nil, nil, nil, false, false, [false, false])
    }

    private var options: JSON {
        let o = AppSettings.shared
        return ["fastBoot": o.fastBoot, "discSpeed": o.discSpeed, "rewind": o.rewindEnabled, "region": o.region, "cartridge": o.cartridge]
    }
    func optionsChanged() {
        let o = options
        host?.send { _ = try? $0.command("options", o) }
        InputCenter.shared.update()
    }
    /// A different region, or cartridge: things to change with it switched off.
    func hardwareChanged() {
        guard isOn else { return }
        keepCards()
        optionsChanged()
        insertCards()
        powerCycle()
    }
    /// A different BIOS: a new console, with the same disc.
    func biosChanged() {
        guard isOn else { return }
        let u = software?.url
        switchOff()
        switchOn()
        if let u { self.do { try start(u) } }
    }
    func applyVolume() {
        let s = AppSettings.shared
        host?.audio.setVolume(s.muted ? 0 : Float(s.volume))
    }
    /// Layers not to draw, by bits; and slots not to play.
    func hide(layers: Int) { hiddenLayers = layers; host?.send { _ = try? $0.command("options", ["hiddenLayers": layers]) } }
    func mute(voices: Int) { mutedVoices = voices; host?.send { _ = try? $0.command("options", ["mutedVoices": voices]) }; debugger.changed() }
    func mute(cd: Bool) { cdMuted = cd; host?.send { _ = try? $0.command("options", ["cdMuted": cd]) }; debugger.changed() }

    private func tick() {
        guard let p = host?.published else { return }
        if driveBusy != p.driveBusy { driveBusy = p.driveBusy }
        if cardBusy != p.cardBusy { cardBusy = p.cardBusy }
        if crashed != p.crashed { crashed = p.crashed }
        let v = paused ? 0 : (p.speed * 20).rounded() / 20
        if speed != v { speed = v }
    }

    private func `do`(_ body: () throws -> Void) {
        do { try body() } catch { self.error = error.localizedDescription }
    }

    func say(_ s: String) {
        notice = s
        Task { try? await Task.sleep(for: .seconds(1.8)); if notice == s { notice = nil } }
    }

    // MARK: Discs and programs

    /// Opens a disc, program or state, as a double-click or a drop does.
    func open(_ u: URL, resume: Bool = false) {
        Windows.open(.console)
        self.do {
            if u.pathExtension.lowercased() == Self.stateType { try loadState(u); return }
            // (Read before it starts: leaving this same game writes a new one.)
            let state = resume ? try? Data(contentsOf: resumeURL(key(for: u))) : nil
            try start(u)
            if let state, let h = host {
                do { try h.ask { try $0.loadState(state) }; say("Picked up where you left off") } catch { say("Starting again: it’s changed since") }
            }
        }
    }

    func openDisc(swap: Bool = false) {
        let p = NSOpenPanel()
        p.allowedContentTypes = (Self.discTypes + (swap ? [] : Self.programTypes + [Self.stateType])).compactMap { UTType(filenameExtension: $0) }
        p.message = swap ? "Choose the disc to swap in" : "Choose a disc image, or a program or its source"
        guard p.runModal() == .OK, let u = p.url else { return }
        if swap { swapDisc(u) } else { open(u) }
    }
    func swapDisc(_ u: URL) { self.do { try start(u, restart: false); say("Swapped the disc") } }

    /// The other discs of a game that has several, beside this one.
    var otherDiscs: [URL] {
        guard let u = disc?.url else { return [] }
        let name = { (u: URL) in u.deletingPathExtension().lastPathComponent.replacingOccurrences(of: #"\(?(disc|disk|cd) ?\d\)?"#, with: "#", options: [.regularExpression, .caseInsensitive]) }
        guard name(u).contains("#") else { return [] }
        let l = (try? FileManager.default.contentsOfDirectory(at: u.deletingLastPathComponent(), includingPropertiesForKeys: nil)) ?? []
        return l.filter { $0.pathExtension.lowercased() == u.pathExtension.lowercased() && name($0) == name(u) }.sorted { $0.path < $1.path }
    }

    /// Opens the lid and takes the disc out; or stops a program, for the start screen.
    func eject() {
        guard let s = software else { return }
        if s.isProgram { saveResume() }
        keepCards()
        software = nil
        host?.send { _ = try? $0.command("eject_disc", ["restart": s.isProgram]) }
        if s.isProgram { resume() }
        debugger.changed()
    }
    func reset() { host?.send { _ = try? $0.command("reset") }; resume(); say("Reset") }
    func powerCycle() { host?.send { _ = try? $0.command("power_cycle") }; resume(); say("Off and on again") }
    /// The same again: a program that's changed is assembled afresh.
    func reload() {
        guard let s = software else { return powerCycle() }
        self.do { try start(s.url); say(s.isSource ? "Assembled again" : "Started again") }
    }

    // MARK: Running

    func togglePause() { if paused { resume() } else { pause() } }
    func pause() { guard isOn else { return }; host?.isPaused = true; paused = true; debugger.changed() }
    func resume() {
        paused = false
        stopReason = nil
        host?.isPaused = false
        debugger.changed()
    }
    func toggleSpeed() { fullSpeed.toggle(); host?.isUnlimited = fullSpeed }
    /// Debuggers attached from outside, which show where it stopped themselves.
    @ObservationIgnored var debuggers = 0
    /// How many there have been: windows that look inside begin again with each.
    private(set) var consoles = 0
    private func stopped(_ r: [String: Any], byAgent: Bool) {
        paused = true
        stopReason = r["text"] as? String ?? "Stopped"
        stopNumber += 1
        debugger.changed(follow: true)
        if r["kind"] as? String == "breakpoint", !byAgent, debuggers == 0 { Windows.open(.debugger) }
    }
    /// It was stopped or set going by someone else (an agent).
    func sync() {
        paused = host?.isPaused ?? false
        if !paused { stopReason = nil }
        debugger.changed(follow: paused)
    }

    func background(_ away: Bool) {
        guard AppSettings.shared.pauseInBackground, isOn else { return }
        if away, !paused { pausedByBackground = true; pause() } else if !away, pausedByBackground { pausedByBackground = false; resume() }
    }

    func rewind(_ seconds: Double) {
        guard let h = host else { return }
        self.do { _ = try h.ask { try $0.command("rewind", ["seconds": seconds]) }; say("Back \(Int(seconds)) second\(seconds == 1 ? "" : "s")"); debugger.changed(follow: true) }
    }

    // MARK: States

    private func stateFolder(_ key: String) -> URL { AppSettings.folder("States/\(key)") }
    private func resumeURL(_ key: String) -> URL { AppSettings.folder.appendingPathComponent("States/\(key)/Resume.\(Self.stateType)") }
    /// (The library knows a disc's serial without opening it.)
    private func key(for u: URL) -> String { Self.key(u, GameLibrary.shared.games.first { $0.path == u.path }?.serial ?? "") }
    func hasResume(_ u: URL) -> Bool { FileManager.default.fileExists(atPath: resumeURL(key(for: u)).path) }

    private func saveResume() {
        guard let h = host, let s = software, Double(h.published.now) > Saturn.hz * 10 else { return }
        _ = stateFolder(s.key)
        try? h.ask { $0.saveState() }.write(to: resumeURL(s.key))
    }

    private func saveState(_ u: URL) throws {
        guard let h = host, let s = software else { throw SaturnError("There’s nothing running to save.") }
        let state = try h.ask { $0.saveState() }
        let info: [String: Any] = ["software": s.url.path, "title": title, "date": Date().timeIntervalSince1970,
                                   "picture": h.published.picture.television?.png?.base64EncodedString() ?? "", "state": state.count]
        // A line of JSON about it, then the state.
        var d = try JSONSerialization.data(withJSONObject: info)
        d.append(0x0A)
        d.append(try (state as NSData).compressed(using: .lz4) as Data)
        try d.write(to: u)
    }

    private func loadState(_ u: URL) throws {
        let d = try Data(contentsOf: u)
        guard d.first == UInt8(ascii: "{"), let nl = d.firstIndex(of: 0x0A), let info = try JSONSerialization.jsonObject(with: d[..<nl]) as? [String: Any] else {
            throw SaturnError("“\(u.lastPathComponent)” isn’t one of MacSaturn’s states.")
        }
        let state = try (Data(d[(nl + 1)...]) as NSData).decompressed(using: .lz4) as Data
        // Its disc, if that isn't the one in.
        if let p = info["software"] as? String, p != software?.url.path {
            guard FileManager.default.fileExists(atPath: p) else { throw SaturnError("This state needs “\((p as NSString).lastPathComponent)”, which isn’t where it was.") }
            try start(URL(fileURLWithPath: p))
        }
        try host?.ask { try $0.loadState(state) }
        debugger.changed(follow: true)
    }

    func quickURL(_ slot: Int) -> URL { AppSettings.folder.appendingPathComponent("States/\(software?.key ?? "none")/Quick \(slot).\(Self.stateType)") }
    func quickSave(_ slot: Int = 1) {
        guard let s = software else { return say("There’s nothing running to save") }
        _ = stateFolder(s.key)
        self.do { try saveState(quickURL(slot)); say("Saved\(slot > 1 ? " in slot \(slot)" : "")") }
    }
    func quickLoad(_ slot: Int = 1) {
        guard FileManager.default.fileExists(atPath: quickURL(slot).path) else { return say("Nothing’s been saved\(slot > 1 ? " in slot \(slot)" : "") yet") }
        self.do { try loadState(quickURL(slot)); say("Loaded") }
    }
    func saveStateAs() {
        let p = NSSavePanel()
        p.nameFieldStringValue = "\(title).\(Self.stateType)"
        if p.runModal() == .OK, let u = p.url { self.do { try saveState(u) } }
    }
    func loadStateFrom() {
        let p = NSOpenPanel()
        p.allowedContentTypes = [UTType(filenameExtension: Self.stateType)].compactMap(\.self)
        if p.runModal() == .OK, let u = p.url { self.do { try loadState(u) } }
    }

    // MARK: Backup memory

    static var cardFolder: URL { AppSettings.folder("Backup Memory") }
    static let cardTypes = ["bkr", "bcr"]
    static func newCard(_ slot: Int) -> String { slot == 0 ? "Internal.bkr" : "Cartridge.bcr" }
    /// Whether there's any there: the console's own always is.
    func hasCard(_ slot: Int) -> Bool { slot == 0 || AppSettings.shared.cartridge == "backup" }
    /// A backup memory's file, in the folder of them.
    func cardName(_ slot: Int) -> String {
        if slot == 0, AppSettings.shared.cardPerGame, let software { return "\(software.key).bkr" }
        return AppSettings.store.string(forKey: "card\(slot)") ?? Self.newCard(slot)
    }
    func cards(_ slot: Int) -> [String] {
        ((try? FileManager.default.contentsOfDirectory(atPath: Self.cardFolder.path)) ?? []).filter { ($0 as NSString).pathExtension.lowercased() == Self.cardTypes[slot] }.sorted()
    }
    func chooseCard(_ slot: Int, _ name: String) {
        keepCards()
        AppSettings.store.set(name, forKey: "card\(slot)")
        insertCards()
    }
    /// Puts each file's contents in the console.
    func insertCards() {
        guard let h = host else { return }
        for slot in 0..<2 {
            guard hasCard(slot) else { cardFiles[slot] = nil; continue }
            let u = Self.cardFolder.appendingPathComponent(cardName(slot))
            if !FileManager.default.fileExists(atPath: u.path) { _ = try? Saturn.command("new_card", ["path": u.path, "slot": slot + 1]) }
            cardFiles[slot] = u
            guard let d = try? Data(contentsOf: u) else { continue }
            // (The same again isn't put in again: it'd end what can be rewound.)
            if (try? h.ask { s in s.card(slot) == d || s.insertCard(slot, d) }) != true {
                cardFiles[slot] = nil
                error = "“\(u.lastPathComponent)” isn’t the right size for backup memory, so nothing will be saved to it."
            }
        }
    }
    private func saveCard(_ slot: Int) {
        guard let u = cardFiles[slot], let d = try? host?.ask({ $0.card(slot) }) else { return }
        do { try d.write(to: u, options: .atomic) } catch { self.error = "The game’s saves couldn’t be written: \(error.localizedDescription)" }
    }
    /// Anything that isn't in its file yet.
    private func keepCards() {
        for slot in 0..<2 { if let u = cardFiles[slot], let d = try? host?.ask({ $0.card(slot) }), d != (try? Data(contentsOf: u)) { saveCard(slot) } }
    }

    // MARK: Pictures and movies

    private func newFile(_ kind: String, _ ext: String) -> URL {
        let f = Date.now.formatted(.iso8601.year().month().day().time(includingFractionalSeconds: false).timeSeparator(.omitted)).replacingOccurrences(of: "T", with: " at ")
        let folder = AppSettings.isSelfTest ? AppSettings.folder : URL.picturesDirectory.appendingPathComponent("MacSaturn")
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        return folder.appendingPathComponent("\(title.replacingOccurrences(of: "/", with: "-")) \(kind) \(f).\(ext)")
    }
    func screenshot() {
        guard let png = host?.published.picture.television?.png else { return }
        let u = newFile("Screenshot", "png")
        self.do { try png.write(to: u); say("Saved to Pictures ▸ MacSaturn") }
    }
    func copyScreenshot() {
        guard let i = host?.published.picture.television else { return }
        NSPasteboard.general.clearContents()
        NSPasteboard.general.writeObjects([NSImage(cgImage: i, size: .zero)])
        say("Copied")
    }
    func toggleRecording() {
        if let r = recorder {
            host?.setRecorder(nil)
            (recorder, recording) = (nil, nil)
            Task { do { try await r.finish(); say("Saved to Pictures ▸ MacSaturn") } catch { self.error = error.localizedDescription } }
        } else {
            self.do {
                let r = try VideoRecorder(url: newFile("Movie", "mp4"))
                (recorder, recording) = (r, r.url)
                host?.setRecorder(r)
            }
        }
    }
}

/// The app's windows, opened from anywhere.
@MainActor
enum Windows {
    enum ID: String { case welcome, console, library, debugger, video = "video-memory", chips, cards, disc, agentSetup = "mcp-setup", agentLog = "mcp-log", whatsNew = "whats-new" }
    static var action: OpenWindowAction?
    static var dismiss: DismissWindowAction?
    static func adopt(_ open: OpenWindowAction, _ dismiss: DismissWindowAction) {
        let first = action == nil
        (action, self.dismiss) = (open, dismiss)
        if first { Task { AppDelegate.ready() } }
    }
    static func open(_ id: ID) {
        action?(id: id.rawValue)
        NSApp.activate()
    }
}
