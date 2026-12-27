import SaturnKit
import SwiftUI

/// What's on the disc: its files, and its tracks.
struct DiscWindow: View {
    struct Item: Identifiable, Hashable {
        var path: String, name: String, size: Int, sector: Int, folder: Bool
        var children: [Item]?
        var id: String { path }
    }
    @State private var machine = Machine.shared
    @State private var items: [Item] = []
    @State private var tracks: [JSON] = []
    @State private var info: JSON = [:]
    @State private var selection: String?
    @State private var error: String?

    var body: some View {
        Group {
            if machine.disc == nil {
                ContentUnavailableView("No disc", systemImage: "opticaldisc", description: Text("Put one in, and its files and tracks are listed here."))
            } else {
                HSplitView {
                    Table(items, children: \.children, selection: $selection) {
                        TableColumn("Name") { i in Label(i.name, systemImage: i.folder ? "folder" : icon(i.name)) }.width(min: 180, ideal: 260)
                        TableColumn("Size") { i in Text(i.folder ? "" : Int64(i.size).formatted(.byteCount(style: .file))).foregroundStyle(.secondary) }.width(80)
                        TableColumn("Sector") { i in Text("\(i.sector)").monospacedDigit().foregroundStyle(.secondary) }.width(70)
                    }
                    .contextMenu(forSelectionType: String.self) { s in if let p = s.first, let i = find(p, items), !i.folder { Button("Extract…") { extract(i) } } } primaryAction: { s in if let p = s.first, let i = find(p, items), !i.folder { extract(i) } }
                    .frame(minWidth: 380)
                    Form {
                        Section("Disc") {
                            LabeledContent("Serial", value: info["serial"] as? String ?? "")
                            LabeledContent("Region", value: info["region"] as? String ?? "")
                            LabeledContent("Calls itself", value: info["title"] as? String ?? "")
                            LabeledContent("Maker", value: info["maker"] as? String ?? "")
                            LabeledContent("Version", value: "\(info["version"] as? String ?? "") \(info["date"] as? String ?? "")")
                            LabeledContent("Starts with", value: info["boot"] as? String ?? "")
                        }
                        Section("Tracks") {
                            ForEach(Array(tracks.enumerated()), id: \.offset) { _, t in
                                let n = t["sectors"] as? Int ?? 0
                                LabeledContent { Text(String(format: "%d:%02d", n / 4500, n / 75 % 60)).monospacedDigit() } label: {
                                    Label("Track \(t["number"] as? Int ?? 0)", systemImage: t["kind"] as? String == "audio" ? "music.note" : "doc.zipper")
                                }
                            }
                        }
                    }.formStyle(.grouped).frame(minWidth: 230, idealWidth: 260, maxWidth: 340)
                }
            }
        }
        .frame(minWidth: 660, minHeight: 400)
        .navigationTitle(machine.disc == nil ? "Disc Contents" : machine.title)
        .toolbar {
            Button { if let s = selection, let i = find(s, items) { extract(i) } } label: { Label("Extract…", systemImage: "square.and.arrow.up") }
                .disabled(selection.flatMap { find($0, items) }.map(\.folder) ?? true).help("Save a copy of this file")
        }
        .alert("Disc Contents", isPresented: Binding(get: { error != nil }, set: { if !$0 { error = nil } })) { Button("OK") {} } message: { Text(error ?? "") }
        .task(id: machine.disc?.url) { await load() }
    }

    private func load() async {
        (items, tracks, info, selection) = ([], [], [:], nil)
        guard let p = machine.disc?.url.path else { return }
        let r = await Task.detached { () -> (JSON, [Item]) in
            func list(_ d: String, _ depth: Int) -> [Item] {
                ((try? Saturn.command("disc_files", ["path": p, "directory": d])) as? [JSON] ?? []).map { f in
                    let n = f["name"] as? String ?? "", folder = f["folder"] as? Bool ?? false, path = d.isEmpty ? n : d + "/" + n
                    return Item(path: path, name: n.replacingOccurrences(of: ";1", with: ""), size: f["size"] as? Int ?? 0, sector: f["sector"] as? Int ?? 0, folder: folder,
                                children: folder && depth < 8 ? list(path, depth + 1) : nil)
                }
            }
            return ((try? Saturn.command("disc", ["path": p])) as? JSON ?? [:], list("", 0))
        }.value
        info = r.0
        tracks = info["tracks"] as? [JSON] ?? []
        items = r.1
    }
    private func find(_ p: String, _ l: [Item]) -> Item? {
        for i in l { if i.path == p { return i }; if let c = i.children, let f = find(p, c) { return f } }
        return nil
    }
    private func icon(_ n: String) -> String {
        switch (n as NSString).pathExtension.uppercased() {
        case "TGA", "PIC", "BMP": "photo"
        case "CPK", "AVI", "MOV", "FMV": "film"
        case "PCM", "SND", "TON", "SEQ", "WAV", "AIF", "XA": "waveform"
        case "TXT": "doc.text"
        default: info["boot"] as? String == n ? "play.square" : "doc"
        }
    }
    private func extract(_ i: Item) {
        guard let p = machine.disc?.url.path else { return }
        let s = NSSavePanel()
        s.nameFieldStringValue = i.name
        guard s.runModal() == .OK, let u = s.url else { return }
        do { try Saturn.command("extract", ["path": p, "file": i.path, "to": u.path]) } catch { self.error = error.localizedDescription }
    }
}
