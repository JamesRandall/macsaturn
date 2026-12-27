import SaturnKit
import SwiftUI
import UniformTypeIdentifiers

/// Backup memory: the console's own and a cartridge's, and what's saved there.
struct CardsWindow: View {
    @State private var machine = Machine.shared
    @State private var version = 0
    var body: some View {
        HStack(alignment: .top, spacing: 0) {
            SlotView(slot: 0, version: $version)
            Divider()
            SlotView(slot: 1, version: $version)
        }
        .frame(minWidth: 700, minHeight: 440)
        .navigationTitle("Backup Memory")
        .toolbar {
            Button { NSWorkspace.shared.open(Machine.cardFolder) } label: { Label("Show in Finder", systemImage: "folder") }.help("Show the files they’re kept in")
        }
    }
}

private struct SlotView: View {
    struct Save: Identifiable { var name: String, comment: String, blocks: Int, size: Int, date: String; var id: String { name } }
    let slot: Int
    @Binding var version: Int
    @State private var machine = Machine.shared
    @State private var settings = AppSettings.shared
    @State private var saves: [Save] = []
    @State private var free = 0
    @State private var blocks = 0
    @State private var formatted = true
    @State private var deleting: Save?
    @State private var naming = false
    @State private var formatting = false
    @State private var name = ""
    @State private var error: String?

    private var card: String { let _ = version; return machine.cardName(slot) }
    private var url: URL { Machine.cardFolder.appendingPathComponent(card) }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Text(slot == 0 ? "Built In" : "Cartridge").font(.title2.bold()).lineLimit(1).fixedSize()
                Light(label: "BUSY", on: machine.cardBusy[slot], colour: .orange)
                Spacer()
                if slot == 0, settings.cardPerGame, machine.software != nil {
                    Text((card as NSString).deletingPathExtension).foregroundStyle(.secondary).help("Each game has its own: change that in Settings")
                } else if machine.hasCard(slot) {
                    Picker("File", selection: Binding(get: { card }, set: { machine.chooseCard(slot, $0); version += 1 })) {
                        ForEach(Array(Set(machine.cards(slot) + [card])).sorted(), id: \.self) { Text(($0 as NSString).deletingPathExtension).tag($0) }
                    }.labelsHidden().fixedSize()
                    Button("New…") { name = ""; naming = true }
                }
            }
            if !machine.hasCard(slot) {
                ContentUnavailableView {
                    Label("No memory cartridge", systemImage: "memorychip")
                } description: {
                    Text(["ram1": "There’s RAM in the slot at the back.", "ram4": "There’s RAM in the slot at the back."][settings.cartridge] ?? "The slot at the back’s empty.")
                } actions: { Button("Put One In") { settings.cartridge = "backup"; machine.hardwareChanged(); version += 1 }.help("The console’s switched off and on, if it’s on") }
            } else if !formatted {
                ContentUnavailableView("Not formatted", systemImage: "memorychip", description: Text("Nothing can be saved there until it is."))
                Button("Format…") { formatting = true }.frame(maxWidth: .infinity)
            } else {
                Text("\(blocks - free) of \(blocks) blocks used").foregroundStyle(.secondary)
                ProgressView(value: Double(blocks - free), total: Double(max(1, blocks)))
                if saves.isEmpty { Text("Nothing saved here yet").foregroundStyle(.secondary).frame(maxWidth: .infinity).padding(.top, 60) }
                ScrollView {
                    VStack(spacing: 6) {
                        ForEach(saves) { s in
                            HStack(spacing: 12) {
                                Image(systemName: "doc").font(.title2).foregroundStyle(Theme.sand).frame(width: 28)
                                VStack(alignment: .leading, spacing: 2) {
                                    Text(s.name).font(.callout.weight(.medium)).lineLimit(1)
                                    Text([s.comment, s.date, "\(s.blocks) block\(s.blocks == 1 ? "" : "s")"].filter { !$0.isEmpty }.joined(separator: " · ")).font(.caption).foregroundStyle(.secondary).lineLimit(1)
                                }
                                Spacer(minLength: 0)
                                Button { export(s) } label: { Image(systemName: "square.and.arrow.up") }.buttonStyle(.borderless).help("Save a copy of this, as a .bup file")
                                Button { deleting = s } label: { Image(systemName: "trash") }.buttonStyle(.borderless).help("Delete this save")
                            }
                            .padding(8).background(.quaternary.opacity(0.5), in: RoundedRectangle(cornerRadius: 9))
                        }
                    }
                }
            }
            if let error { Text(error).foregroundStyle(.red).font(.callout) }
            Spacer(minLength: 0)
            if machine.hasCard(slot), formatted {
                HStack { Button("Import a Save…") { bringIn() }; Spacer(); Button("Format…") { formatting = true } }
            }
        }
        .padding(18)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .task(id: "\(version) \(card) \(machine.cardBusy[slot]) \(machine.isOn) \(settings.cartridge)") { await load() }
        .confirmationDialog("Delete “\(deleting?.name ?? "")”?", isPresented: Binding(get: { deleting != nil }, set: { if !$0 { deleting = nil } })) {
            Button("Delete", role: .destructive) { if let s = deleting { change("delete_save", ["name": s.name]) } }
        } message: { Text("This can’t be undone.") }
        .confirmationDialog("Format “\((card as NSString).deletingPathExtension)”?", isPresented: $formatting) {
            Button("Format", role: .destructive) { change("format_card", [:]) }
        } message: { Text("Everything saved there is lost. This can’t be undone.") }
        .alert("New Backup Memory", isPresented: $naming) {
            TextField("Name", text: $name)
            Button("Create") { create() }
            Button("Cancel", role: .cancel) {}
        }
        .dropDestination(for: URL.self) { u, _ in u.first { $0.pathExtension.lowercased() == "bup" }.map { change("import_save", [machine.host == nil ? "from" : "path": $0.path]) }; return true }
    }

    private func load() async {
        guard machine.hasCard(slot) else { return }
        // From the console, if it's on: the file's a moment behind.
        let d: JSON
        if let h = machine.host { d = (try? await h.answer { [slot] s in s.object("card", ["slot": slot + 1]) }) ?? [:] }
        else {
            if !FileManager.default.fileExists(atPath: url.path) { _ = try? Saturn.command("new_card", ["path": url.path, "slot": slot + 1]) }
            d = (try? Saturn.command("card", ["path": url.path])) as? JSON ?? [:]
        }
        show(d)
    }
    private func show(_ d: JSON) {
        (formatted, free, blocks) = (d["formatted"] as? Bool ?? false, d["free"] as? Int ?? 0, d["blocks"] as? Int ?? 0)
        saves = (d["saves"] as? [JSON] ?? []).map { s in
            Save(name: s["name"] as? String ?? "", comment: s["comment"] as? String ?? "", blocks: s["blocks"] as? Int ?? 1, size: s["size"] as? Int ?? 0, date: s["date"] as? String ?? "")
        }
    }
    /// In the console, which then writes the file; or if it's off, in the file.
    private func change(_ command: String, _ a: JSON) {
        error = nil
        let slot = slot, u = url
        Task {
            do {
                if let h = machine.host {
                    show(try h.ask { try $0.command(command, a.merging(["slot": slot + 1]) { x, _ in x }) as? JSON ?? [:] })
                } else if command == "format_card" {
                    try Saturn.command("new_card", ["path": u.path, "slot": slot + 1])
                    await load()
                } else { show(try Saturn.command(command, a.merging(["path": u.path]) { _, y in y }) as? JSON ?? [:]) }
            } catch { self.error = error.localizedDescription }
        }
    }
    private func export(_ s: Save) {
        let p = NSSavePanel()
        p.nameFieldStringValue = s.name + ".bup"
        guard p.runModal() == .OK, let to = p.url else { return }
        do {
            if let h = machine.host { let slot = slot; _ = try h.ask { try $0.command("export_save", ["slot": slot + 1, "name": s.name, "path": to.path]) } }
            else { try Saturn.command("export_save", ["path": url.path, "name": s.name, "to": to.path]) }
            error = nil
        } catch { self.error = error.localizedDescription }
    }
    private func bringIn() {
        let p = NSOpenPanel()
        p.allowedContentTypes = [UTType(filenameExtension: "bup")].compactMap(\.self)
        p.message = "Choose a saved game: a .bup file"
        if p.runModal() == .OK, let u = p.url { change("import_save", [machine.host == nil ? "from" : "path": u.path]) }
    }
    private func create() {
        let n = name.trimmingCharacters(in: .whitespaces).components(separatedBy: CharacterSet(charactersIn: "/:")).joined(separator: "-") + "." + Machine.cardTypes[slot]
        guard n.count > 4 else { return }
        let u = Machine.cardFolder.appendingPathComponent(n)
        guard !FileManager.default.fileExists(atPath: u.path) else { error = "There’s already one called “\((n as NSString).deletingPathExtension)”."; return }
        do { try Saturn.command("new_card", ["path": u.path, "slot": slot + 1]); error = nil; machine.chooseCard(slot, n); version += 1 } catch { self.error = error.localizedDescription }
    }
}
