import AppKit
import SaturnKit
import SwiftUI

/// A disc image of the user's own.
struct Game: Identifiable, Codable, Equatable {
    var id = UUID()
    var path: String
    var title: String
    /// What the disc calls itself.
    var header: String?
    var serial = ""
    var region = ""
    var added = Date()
    var lastPlayed: Date?
    var url: URL { URL(fileURLWithPath: path) }
    var exists: Bool { FileManager.default.fileExists(atPath: path) }
    var classic: Classic? { Classic.matching(title: title.replacingOccurrences(of: #" \(.*\)$"#, with: "", options: .regularExpression), header: header) }
    var detail: String { [serial, region].filter { !$0.isEmpty }.joined(separator: " · ") }
}

/// The user's games. It only knows about discs they've shown it: nothing's
/// downloaded.
@MainActor @Observable
final class GameLibrary {
    static let shared = GameLibrary()
    private(set) var games: [Game] = []
    private(set) var adding = false
    @ObservationIgnored private let file = AppSettings.folder.appendingPathComponent("Library.json")
    @ObservationIgnored private let covers = AppSettings.folder("Covers")
    @ObservationIgnored private var coverCache: [UUID: NSImage] = [:]

    init() {
        if let d = try? Data(contentsOf: file), let g = try? JSONDecoder().decode([Game].self, from: d) { games = g }
    }
    private func save() { try? JSONEncoder().encode(games).write(to: file, options: .atomic) }

    /// "Legend, The (Europe) (Disc 1)" is The Legend (Disc 1).
    nonisolated static func tidy(_ name: String) -> String {
        var s = name.replacingOccurrences(of: "_", with: " ")
        let disc = s.range(of: #"\((disc|disk|cd) ?\d+[^\)]*\)"#, options: [.regularExpression, .caseInsensitive]).map { String(s[$0]) }
        s = s.replacingOccurrences(of: #"\s*[\(\[][^\)\]]*[\)\]]"#, with: "", options: .regularExpression)
        s = s.replacingOccurrences(of: #"^(.*?), (The|A|An)\b(.*)$"#, with: "$2 $1$3", options: .regularExpression)
        if s == s.lowercased(), !s.contains(" ") { s = s.replacingOccurrences(of: "-", with: " ") }
        if s == s.lowercased() { s = s.capitalized }
        s = s.trimmingCharacters(in: .whitespaces)
        return (s.isEmpty ? name : s) + (disc.map { " " + $0 } ?? "")
    }

    nonisolated private static func read(_ u: URL) -> Game? {
        var g = Game(path: u.path, title: tidy(u.deletingPathExtension().lastPathComponent))
        guard let kind = try? Saturn.command("kind", ["path": u.path]) as? String else { return nil }
        if kind == "program" { g.region = Machine.sourceTypes.contains(u.pathExtension.lowercased()) ? "Source" : "Program"; return g }
        // (All sorts of things are discs: it has to say it's the Saturn's.)
        guard let d = try? Saturn.command("disc", ["path": u.path]) as? JSON, d["saturn"] as? Bool == true else { return nil }
        (g.header, g.serial, g.region) = (d["title"] as? String, d["serial"] as? String ?? "", d["region"] as? String ?? "")
        if let c = g.classic { g.title = c.title + (g.title.range(of: #" \([^\)]*\)$"#, options: .regularExpression).map { String(g.title[$0]) } ?? "") }
        return g
    }

    nonisolated private static func discs(in urls: [URL]) -> [URL] {
        var found: [URL] = []
        for u in urls {
            var dir: ObjCBool = false
            guard FileManager.default.fileExists(atPath: u.path, isDirectory: &dir) else { continue }
            if dir.boolValue {
                // (Source in folders is mostly parts of things.)
                let e = FileManager.default.enumerator(at: u, includingPropertiesForKeys: nil, options: [.skipsHiddenFiles, .skipsPackageDescendants])
                while let f = e?.nextObject() as? URL { if Machine.discTypes.contains(f.pathExtension.lowercased()) { found.append(f) } }
            } else if (Machine.discTypes + Machine.programTypes).contains(u.pathExtension.lowercased()) { found.append(u) }
        }
        // A cue sheet speaks for its bins, a ccd for its img, and an mds for its mdf.
        let sheets = Set(found.filter { ["cue", "ccd", "mds"].contains($0.pathExtension.lowercased()) }.map { $0.deletingLastPathComponent().path })
        return found.filter { !["bin", "img", "mdf", "iso"].contains($0.pathExtension.lowercased()) || !sheets.contains($0.deletingLastPathComponent().path) }
    }

    /// Adds discs, or everything in folders.
    func add(_ urls: [URL]) async -> Int {
        adding = true
        defer { adding = false }
        let known = Set(games.map(\.path))
        let new = await Task.detached { Self.discs(in: urls).filter { !known.contains($0.path) }.compactMap(Self.read) }.value
        games += new
        games.sort { $0.title.localizedStandardCompare($1.title) == .orderedAscending }
        save()
        return new.count
    }

    func remove(_ g: Game) { games.removeAll { $0.id == g.id }; setCover(g, nil); save() }
    func rename(_ g: Game, _ title: String) { change(g.id) { $0.title = title } }
    private func change(_ id: UUID, _ f: (inout Game) -> Void) {
        guard let i = games.firstIndex(where: { $0.id == id }) else { return }
        f(&games[i])
        save()
    }

    func played(_ u: URL) {
        // (What comes with the app has its own shelf.)
        guard !Included.all.contains(where: { $0.url?.path == u.path }) else { return }
        if !games.contains(where: { $0.path == u.path }), let g = Self.read(u) {
            games.append(g)
            games.sort { $0.title.localizedStandardCompare($1.title) == .orderedAscending }
        }
        if let g = games.first(where: { $0.path == u.path }) { change(g.id) { $0.lastPlayed = .now } }
    }
    func title(for u: URL) -> String { games.first { $0.path == u.path }?.title ?? Self.tidy(u.deletingPathExtension().lastPathComponent) }
    func owned(_ c: Classic) -> Game? { games.first { $0.classic?.id == c.id && $0.exists } }
    var recent: [Game] { games.filter { $0.lastPlayed != nil && $0.exists }.sorted { $0.lastPlayed! > $1.lastPlayed! } }

    // MARK: Covers

    private func coverURL(_ g: Game) -> URL { covers.appendingPathComponent("\(g.id).png") }
    /// Their own picture, or one beside the disc with its name (or "cover").
    func cover(_ g: Game) -> NSImage? {
        if let c = coverCache[g.id] { return c }
        let folder = g.url.deletingLastPathComponent(), name = g.url.deletingPathExtension().lastPathComponent
        let places = [coverURL(g)] + ["png", "jpg", "jpeg"].flatMap { [folder.appendingPathComponent("\(name).\($0)"), folder.appendingPathComponent("cover.\($0)")] }
        guard let i = places.lazy.compactMap({ NSImage(contentsOf: $0) }).first else { return nil }
        coverCache[g.id] = i
        return i
    }
    func setCover(_ g: Game, _ i: NSImage?) {
        coverCache[g.id] = i
        if let i, let t = i.tiffRepresentation, let png = NSBitmapImageRep(data: t)?.representation(using: .png, properties: [:]) { try? png.write(to: coverURL(g)) } else { try? FileManager.default.removeItem(at: coverURL(g)) }
        games = games
    }
}
