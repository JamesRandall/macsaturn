import SaturnKit
import CGtk
import Foundation

/// Backup memory: the console's own and a cartridge's, and what's saved there.
@MainActor
enum CardsWindow {
    static func make() -> Window {
        let all = (0..<2).map(CardPane.init)
        // (A change to what's in one can change what's in the other.)
        for p in all { p.changed = { for p in all { p.load() } } }
        let bar = HeaderBar()
        bar.end(Button(icon: "folder-open-symbolic") { Launcher.open(Machine.cardFolder) }.tooltip("Show the files they’re kept in"))
        let w = toolWindow("Backup Memory", 800, 540, header: bar, Box(.horizontal) { all[0].box; Box(.vertical) { all[1].box }.style("beside") }.homogeneous())
        w.minimumSize(width: 700, height: 440)
        return w
    }
}

@MainActor
private final class CardPane {
    private struct Save { var name: String, comment: String, blocks: Int, date: String }
    let slot: Int
    let box = Box(.vertical, spacing: 12).margin(18).expand()
    var changed: () -> Void = {}
    private var m: Machine { .shared }
    private var s: AppSettings { .shared }
    private var saves: [Save] = []
    private var free = 0, blocks = 0, formatted = true, error: String?
    private let picker = DropDown([]), new = Button("New…"), own = Label("", style: "dim-label").ellipsize()
    private let trouble = Label("", style: "error").xalign(0).wrap()
    private let body = Box(.vertical, spacing: 12).expand(), footer = Box(.horizontal)
    private var names: [String] = [], shown = "", filling = false

    private var card: String { m.cardName(slot) }
    private var url: URL { Machine.cardFolder.appendingPathComponent(card) }
    private func plain(_ n: String) -> String { (n as NSString).deletingPathExtension }

    init(_ slot: Int) {
        self.slot = slot
        box.keep(self)
        box.append(Box(.horizontal, spacing: 8) {
            Label(slot == 0 ? "Built In" : "Cartridge", style: "title-2")
            ConsoleWindow.light("BUSY", Paint(1, 0.6, 0.1)) { Machine.shared.cardBusy[slot] }
            Spacer()
            own; picker; new
        }.expand(horizontal: true, vertical: false))
        box.append(body)
        box.append(trouble)
        footer.append(Button("Import a Save…") { [unowned self] in Platform.choose(["bup"], "Choose a saved game: a .bup file") { self.bringIn($0) } })
        footer.append(Spacer())
        footer.append(Button("Format…") { [unowned self] in format() })
        box.append(footer.expand(horizontal: true, vertical: false))
        own.tooltip("Each game has its own: change that in Preferences")
        picker.accessibleLabel("File")
        picker.object.onChange("selected") { [unowned self] in
            // (Filling it chooses something, for a moment: that isn't anybody's choice.)
            guard !filling, names.indices.contains(picker.selected), names[picker.selected] != card else { return }
            m.chooseCard(slot, names[picker.selected])
            error = nil
            changed()
        }
        new.onClicked { [unowned self] in Ask.words("New Backup Memory", nil, "", "C_reate") { self.create($0) } }
        box.track { [unowned self] in
            _ = (m.cardBusy[slot], m.isOn, m.software, s.cartridge, s.cardPerGame)
            MainLoop.after(0) { [weak self] in self?.load() }
        }
        box.onDropFiles { [unowned self] u, _, _ in
            guard let f = u.first(where: { $0.pathExtension.lowercased() == "bup" }) else { return false }
            bringIn(f)
            return true
        }
    }

    func load() {
        guard m.hasCard(slot) else { return show([:]) }
        // From the console, if it's on: the file's a moment behind.
        if let h = m.host {
            let n = slot + 1
            Task { @MainActor [weak self] in
                let d = try? await h.answer { Answer(json: $0.object("card", ["slot": n])) }
                self?.show(d?.json ?? [:])
            }
        } else {
            if !FileManager.default.fileExists(atPath: url.path) { _ = try? Saturn.command("new_card", ["path": url.path, "slot": slot + 1]) }
            show((try? Saturn.command("card", ["path": url.path])) as? JSON ?? [:])
        }
    }
    private struct Answer: @unchecked Sendable { let json: JSON }

    private func show(_ d: JSON) {
        (formatted, free, blocks) = (d["formatted"] as? Bool ?? false, d["free"] as? Int ?? 0, d["blocks"] as? Int ?? 0)
        saves = (d["saves"] as? [JSON] ?? []).map { s in
            Save(name: s["name"] as? String ?? "", comment: s["comment"] as? String ?? "", blocks: s["blocks"] as? Int ?? 1, date: s["date"] as? String ?? "")
        }
        let has = m.hasCard(slot), perGame = slot == 0 && s.cardPerGame && m.software != nil
        own.isVisible = perGame
        own.text = plain(card)
        picker.isVisible = has && !perGame
        new.isVisible = picker.isVisible
        names = Array(Set(m.cards(slot) + [card])).sorted()
        filling = true
        picker.setItems(names.map(plain), selected: names.firstIndex(of: card) ?? 0)
        filling = false
        trouble.isVisible = error != nil
        trouble.text = error ?? ""
        footer.isVisible = has && formatted
        // (Made again only if it's different, so that a button isn't taken away as it's pressed.)
        let now = "\(has) \(formatted) \(s.cartridge) \(free) \(blocks) \(saves)"
        guard now != shown else { return }
        shown = now
        body.set {
            if !has {
                StatusPage(icon: "media-flash-symbolic", title: "No memory cartridge", description: s.cartridge.hasPrefix("ram") ? "There’s RAM in the slot at the back." : "The slot at the back’s empty.",
                           child: Button("Put One In") { [unowned self] in s.cartridge = "backup"; m.hardwareChanged(); changed() }.style("pill").tooltip("The console’s switched off and on, if it’s on").align(horizontal: GTK_ALIGN_CENTER)).compact().expand()
            } else if !formatted {
                StatusPage(icon: "media-flash-symbolic", title: "Not formatted", description: "Nothing can be saved there until it is.",
                           child: Button("Format…") { [unowned self] in format() }.style("pill").align(horizontal: GTK_ALIGN_CENTER)).compact().expand()
            } else {
                Label("\(blocks - free) of \(blocks) blocks used", style: "dim-label").xalign(0)
                amount()
                if saves.isEmpty { Label("Nothing saved here yet", style: "dim-label").margin(top: 60).align(horizontal: GTK_ALIGN_CENTER, vertical: GTK_ALIGN_START).expand() } else {
                    ScrolledWindow(Box(.vertical, spacing: 6) { saves.map(row) }, horizontal: GTK_POLICY_NEVER).expand()
                }
            }
        }
    }
    private func amount() -> Widget {
        let b = ProgressBar()
        b.fraction = Double(blocks - free) / Double(max(1, blocks))
        return b
    }
    private func row(_ s: Save) -> Widget {
        let export = Button(icon: "document-send-symbolic") { [unowned self] in export(s) }.style("flat").tooltip("Save a copy of this, as a .bup file")
        let delete = Button(icon: "user-trash-symbolic") { [unowned self] in
            Ask.confirm("Delete “\(s.name)”?", "This can’t be undone.", "_Delete") { self.change("delete_save", ["name": s.name]) }
        }.style("flat").tooltip("Delete this save")
        return Box(.horizontal, spacing: 10) {
            Icon("text-x-generic-symbolic", size: 24).style("sand")
            Box(.vertical, spacing: 2) {
                Label(s.name, style: "heading").xalign(0).ellipsize()
                Label([s.comment, s.date, "\(s.blocks) block\(s.blocks == 1 ? "" : "s")"].filter { !$0.isEmpty }.joined(separator: " · "), style: "caption", "dim-label").xalign(0).ellipsize()
            }.expand(horizontal: true)
            export; delete
        }.style("save")
    }

    /// In the console, which then writes the file; or if it's off, in the file.
    private func change(_ command: String, _ a: JSON) {
        error = nil
        do {
            if let h = m.host {
                let slot = slot
                show(try h.ask { try $0.command(command, a.merging(["slot": slot + 1]) { x, _ in x }) as? JSON ?? [:] })
            } else if command == "format_card" {
                try Saturn.command("new_card", ["path": url.path, "slot": slot + 1])
                load()
            } else { show(try Saturn.command(command, a.merging(["path": url.path]) { _, y in y }) as? JSON ?? [:]) }
        } catch { fail(error) }
    }
    private func fail(_ e: Error) { error = e.localizedDescription; load() }
    private func format() {
        Ask.confirm("Format “\(plain(card))”?", "Everything saved there is lost. This can’t be undone.", "_Format") { self.change("format_card", [:]) }
    }
    private func export(_ s: Save) {
        Platform.save(as: s.name + ".bup") { [self] to in
            do {
                if let h = m.host { let slot = slot; _ = try h.ask { try $0.command("export_save", ["slot": slot + 1, "name": s.name, "path": to.path]) } }
                else { try Saturn.command("export_save", ["path": url.path, "name": s.name, "to": to.path]) }
                error = nil
                load()
            } catch { fail(error) }
        }
    }
    private func bringIn(_ u: URL) { change("import_save", [m.host == nil ? "from" : "path": u.path]) }
    private func create(_ name: String) {
        let n = name.trimmingCharacters(in: .whitespaces).components(separatedBy: CharacterSet(charactersIn: "/:")).joined(separator: "-") + "." + Machine.cardTypes[slot]
        guard n.count > 4 else { return }
        let u = Machine.cardFolder.appendingPathComponent(n)
        guard !FileManager.default.fileExists(atPath: u.path) else { return fail(SaturnError("There’s already one called “\(plain(n))”.")) }
        do { try Saturn.command("new_card", ["path": u.path, "slot": slot + 1]); error = nil; m.chooseCard(slot, n); changed() } catch { fail(error) }
    }
}
