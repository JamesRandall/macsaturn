import SaturnKit
import CGtk
import Foundation

/// What's on the disc: its files, and its tracks.
@MainActor
enum DiscWindow {
    struct Item: Sendable {
        var path: String, name: String, size: Int, sector: Int, folder: Bool, depth: Int
    }

    static func make() -> Window {
        let m = Machine.shared
        // Every file, each folder's after it; those that can be seen; and the folders that are open.
        var all: [Item] = [], seen: [Item] = [], open: Set<String> = [], loaded: URL?
        let table = Table(), facts = FactsView(), extract = Button(icon: "document-send-symbolic").tooltip("Save a copy of this file")
        table.column("Name", expand: true) { r in
            let i = seen[r]
            return String(repeating: "      ", count: i.depth) + (i.folder ? open.contains(i.path) ? "▾  " : "▸  " : "     ") + i.name
        }
        table.column("Size", width: 90, alignRight: true) { seen[$0].folder ? "" : bytes(seen[$0].size) }
        table.column("Sector", width: 80, alignRight: true) { "\(seen[$0].sector)" }
        func list() {
            seen = all.filter { i in
                var p = (i.path as NSString).deletingLastPathComponent
                while !p.isEmpty { if !open.contains(p) { return false }; p = (p as NSString).deletingLastPathComponent }
                return true
            }
            table.reload(count: seen.count)
        }
        func save(_ i: Item) {
            guard let p = m.disc?.url.path else { return }
            Platform.save(as: i.name) { u in
                do { try Saturn.command("extract", ["path": p, "file": i.path, "to": u.path]) } catch { Ask.tell("Disc Contents", error.localizedDescription) }
            }
        }
        func chosen() -> Item? { table.selectedRows.first.flatMap { seen.indices.contains($0) ? seen[$0] : nil } }
        func look() { extract.isEnabled = chosen().map { !$0.folder } ?? false }
        table.onSelectionChanged { _ in look() }
        table.onActivate { r in
            guard seen.indices.contains(r) else { return }
            let i = seen[r]
            guard i.folder else { return save(i) }
            if open.remove(i.path) == nil { open.insert(i.path) }
            list()
            look()
        }
        table.onContextClick { x, y in if let i = chosen(), !i.folder { contextMenu(table, x, y, [("Extract…", { save(i) })]) } }
        extract.onClicked { if let i = chosen(), !i.folder { save(i) } }
        look()

        let side = ScrolledWindow(facts.box.margin(18), horizontal: GTK_POLICY_NEVER).size(width: 270)
        let split = Paned(.horizontal, start: ScrolledWindow(table).expand(), end: side, position: 500).resizes(start: true, end: false)
        let pages = Stack().expand()
        pages.add(StatusPage(icon: "media-optical-symbolic", title: "No disc", description: "Put one in, and its files and tracks are listed here."), name: "none")
        pages.add(split, name: "disc")
        let title = WindowTitle("Disc Contents")
        let w = toolWindow("Disc Contents", 800, 540, header: HeaderBar(title: title).start(extract), pages)
        w.minimumSize(width: 660, height: 400)
        func load() {
            let u = m.disc?.url
            pages.visible = u == nil ? "none" : "disc"
            title.title = u == nil ? "Disc Contents" : m.title
            w.title = title.title
            guard u != loaded else { return }
            (loaded, all, open) = (u, [], [])
            list()
            look()
            facts.show([])
            guard let u else { return }
            Task { @MainActor in
                let r = await Task.detached { Contents(u.path) }.value
                guard loaded == u else { return }
                all = r.items
                list()
                facts.show(r.facts)
            }
        }
        w.track { _ = (m.disc, m.title); MainLoop.after(0) { load() } }
        return w
    }

    private static func bytes(_ n: Int) -> String {
        n < 1000 ? "\(n) bytes" : n < 1_000_000 ? "\((n + 500) / 1000) KB" : String(format: "%.1f MB", Double(n) / 1e6)
    }

    /// (Read somewhere other than the main thread: a zipped disc takes a moment.)
    private struct Contents: @unchecked Sendable {
        var items: [Item] = [], facts: [Facts] = []
        init(_ p: String) {
            var found: [Item] = []
            func add(_ d: String, _ depth: Int) {
                for f in (try? Saturn.command("disc_files", ["path": p, "directory": d])) as? [JSON] ?? [] {
                    let n = f["name"] as? String ?? "", folder = f["folder"] as? Bool ?? false, path = d.isEmpty ? n : d + "/" + n
                    found.append(Item(path: path, name: n.replacingOccurrences(of: ";1", with: ""), size: f["size"] as? Int ?? 0, sector: f["sector"] as? Int ?? 0, folder: folder, depth: depth))
                    if folder, depth < 8 { add(path, depth + 1) }
                }
            }
            add("", 0)
            items = found
            let info = (try? Saturn.command("disc", ["path": p])) as? JSON ?? [:]
            func word(_ k: String) -> String { info[k] as? String ?? "" }
            facts = [
                Facts("Disc", [("Serial", word("serial")), ("Region", word("region")), ("Calls itself", word("title")), ("Maker", word("maker")), ("Version", word("version") + " " + word("date")), ("Starts with", word("boot"))]),
                Facts("Tracks", (info["tracks"] as? [JSON] ?? []).map { t in
                    let n = t["sectors"] as? Int ?? 0
                    return ("Track \(t["number"] as? Int ?? 0)" + (t["kind"] as? String == "audio" ? " ♪" : ", data"), String(format: "%d:%02d", n / 4500, n / 75 % 60))
                }),
            ]
        }
    }
}
