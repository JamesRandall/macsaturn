import Foundation
import Observation
import SaturnKit

/// What Settings remembers.
@MainActor @Observable
final class AppSettings {
    static let shared = AppSettings()
    /// Self-tests keep their settings (and files) apart from the user's.
    nonisolated static let selfTestFolder: URL? = ProcessInfo.processInfo.environment["MACSATURN_SELFTEST"].map { URL(fileURLWithPath: $0) }
    nonisolated static var isSelfTest: Bool { selfTestFolder != nil }
    nonisolated(unsafe) static let store: UserDefaults = {
        #if os(Linux)
        guard isSelfTest else { return KeptDefaults(suiteName: nil)! }
        #else
        guard isSelfTest else { return .standard }
        #endif
        let d = UserDefaults(suiteName: "com.accidentalfish.macsaturn.selftest")!
        d.removePersistentDomain(forName: "com.accidentalfish.macsaturn.selftest")
        return d
    }()
    /// Application Support/MacSaturn.
    nonisolated static let folder: URL = {
        let base = selfTestFolder?.appendingPathComponent("Support")
            ?? URL.applicationSupportDirectory.appendingPathComponent("MacSaturn")
        try? FileManager.default.createDirectory(at: base, withIntermediateDirectories: true)
        return base
    }()
    nonisolated static func folder(_ name: String) -> URL {
        let u = folder.appendingPathComponent(name)
        try? FileManager.default.createDirectory(at: u, withIntermediateDirectories: true)
        return u
    }

    private static func get<T>(_ key: String, _ or: T) -> T { store.object(forKey: key) as? T ?? or }
    private static func set(_ key: String, _ v: Any?) { store.set(v, forKey: key) }

    var displayStyle = DisplayStyle(rawValue: get("displayStyle", "")) ?? .crt { didSet { Self.set("displayStyle", displayStyle.rawValue) } }
    /// Dots as wide as they're tall, and not as a television has them.
    var squarePixels = get("squarePixels", false) { didSet { Self.set("squarePixels", squarePixels) } }
    var volume = get("volume", 0.8) { didSet { Self.set("volume", volume) } }
    var muted = get("muted", false) { didSet { Self.set("muted", muted) } }
    /// Which console: "auto" goes by the disc.
    var region = get("region", "auto") { didSet { Self.set("region", region) } }
    /// What's in the slot at the back: "none", "backup", "ram1" or "ram4".
    var cartridge = get("cartridge", "ram4") { didSet { Self.set("cartridge", cartridge) } }
    var fastBoot = get("fastBoot", true) { didSet { Self.set("fastBoot", fastBoot) } }
    /// Times the real drive's speed.
    var discSpeed = get("discSpeed", 1) { didSet { Self.set("discSpeed", discSpeed) } }
    /// A BIOS file's name in the BIOS folder; empty is ours.
    var bios = get("bios", "") { didSet { Self.set("bios", bios) } }
    /// Each game has its own backup memory; otherwise they share.
    var cardPerGame = get("cardPerGame", false) { didSet { Self.set("cardPerGame", cardPerGame) } }
    var rewindEnabled = get("rewind", true) { didSet { Self.set("rewind", rewindEnabled) } }
    var pauseInBackground = get("pauseInBackground", false) { didSet { Self.set("pauseInBackground", pauseInBackground) } }
    var servesAgents = get("servesAgents", true) { didSet { Self.set("servesAgents", servesAgents) } }
    var ports: [PortDevice] = [PortDevice(rawValue: UInt8(get("port0", 1))) ?? .pad, PortDevice(rawValue: UInt8(get("port1", 0))) ?? .none] {
        didSet { Self.set("port0", Int(ports[0].rawValue)); Self.set("port1", Int(ports[1].rawValue)) }
    }
    var mouseSpeed = get("mouseSpeed", 1.0) { didSet { Self.set("mouseSpeed", mouseSpeed) } }
    var recentGames: [String] = get("recentGames", []) { didSet { Self.set("recentGames", recentGames) } }
    var keyMap: [UInt16: KeyAction] = KeyAction.load() { didSet { KeyAction.save(keyMap) } }

    func remember(_ game: URL) {
        recentGames = Array(([game.path] + recentGames.filter { $0 != game.path }).prefix(12))
    }

    // MARK: BIOSes

    static var biosFolder: URL { folder("BIOS") }
    struct BIOS: Identifiable, Hashable { let file: String, name: String; var id: String { file } }
    var bioses: [BIOS] {
        let files = (try? FileManager.default.contentsOfDirectory(at: Self.biosFolder, includingPropertiesForKeys: nil)) ?? []
        return files.compactMap { u in
            guard let r = try? Saturn.command("bios", ["path": u.path]) as? JSON, r["valid"] as? Bool == true else { return nil }
            return BIOS(file: u.lastPathComponent, name: r["name"] as? String ?? u.lastPathComponent)
        }.sorted { $0.name < $1.name }
    }
    func addBIOS(_ u: URL) throws {
        let r = try Saturn.command("bios", ["path": u.path]) as? JSON
        guard r?["valid"] as? Bool == true else { throw SaturnError("“\(u.lastPathComponent)” isn’t a Saturn’s BIOS: they’re exactly 512 KB.") }
        let to = Self.biosFolder.appendingPathComponent(u.lastPathComponent)
        if to.standardizedFileURL != u.standardizedFileURL {
            try? FileManager.default.removeItem(at: to)
            try FileManager.default.copyItem(at: u, to: to)
        }
        bios = u.lastPathComponent
    }
    /// The one that's chosen: nothing is ours.
    func biosData() -> Data { bios.isEmpty ? Data() : (try? Data(contentsOf: Self.biosFolder.appendingPathComponent(bios))) ?? Data() }

    /// Something that comes with the app: in its Resources, or in the source tree's.
    nonisolated static func resource(_ name: String) -> URL? {
        #if os(Linux)
        Files.shared(name, source: "resources/" + name)
        #else
        [Bundle.main.resourceURL, URL(fileURLWithPath: #filePath).deletingLastPathComponent().appendingPathComponent("../../../resources").standardized]
            .compactMap { $0?.appendingPathComponent(name) }.first { FileManager.default.fileExists(atPath: $0.path) }
        #endif
    }
}

enum DisplayStyle: String, CaseIterable, Identifiable {
    case sharp, smooth, crt
    var id: Self { self }
    var name: String {
        switch self {
        case .sharp: "Sharp Pixels"
        case .smooth: "Smooth"
        case .crt: "CRT"
        }
    }
}
