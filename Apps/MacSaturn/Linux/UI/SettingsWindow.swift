import SaturnKit
import CGtk
import Foundation

@MainActor
enum SettingsWindow {
    private static var s: AppSettings { .shared }
    private static var m: Machine { .shared }
    private(set) static var open: Dialog?

    static func show(_ page: String = "general") {
        if open != nil { return }
        let pages = ViewStack().add(general(), name: "general", title: "General", icon: "preferences-system-symbolic").add(picture(), name: "picture", title: "Picture & Sound", icon: "video-display-symbolic")
            .add(controllers(), name: "controllers", title: "Controllers", icon: "input-gaming-symbolic").add(bios(), name: "bios", title: "BIOS", icon: "media-flash-symbolic")
        pages.visible = page
        let d = Dialog(title: "Preferences", content: ToolbarView(content: pages).top(HeaderBar(title: pages.switcher(narrow: true))), width: 740, height: 620)
        open = d
        d.onClosed { open = nil }
        d.present(over: Ask.parent)
    }

    /// A switch for a setting, that follows it wherever it's changed.
    static func toggle(_ title: String, _ about: String? = nil, _ path: ReferenceWritableKeyPath<AppSettings, Bool>, _ then: @escaping () -> Void = {}) -> SwitchRow {
        let r = SwitchRow(title, subtitle: about, isOn: s[keyPath: path]) { if s[keyPath: path] != $0 { s[keyPath: path] = $0; then() } }
        r.track { r.isOn = s[keyPath: path] }
        return r
    }
    static func pick<T: Equatable>(_ title: String, _ about: String? = nil, _ all: [(T, String)], _ path: ReferenceWritableKeyPath<AppSettings, T>, _ then: @escaping () -> Void = {}) -> ComboRow {
        let r = ComboRow(title, subtitle: about, items: all.map(\.1), selected: all.firstIndex { $0.0 == s[keyPath: path] } ?? 0) { if s[keyPath: path] != all[$0].0 { s[keyPath: path] = all[$0].0; then() } }
        linux_preferences_combo_row_full_labels(cast(r.widget))
        r.track { r.selected = all.firstIndex { $0.0 == s[keyPath: path] } ?? 0 }
        return r
    }

    private static func general() -> Widget {
        let all = LaunchScreen.allCases
        return PreferencesPage {
            PreferencesGroup {
                ComboRow("When \(App.name) opens, show", items: all.map(\.title), selected: all.firstIndex(of: LaunchScreen.preference) ?? 0) { AppSettings.store.set(all[$0].rawValue, forKey: LaunchScreen.key) }
                Updates.row()
            }
            PreferencesGroup(title: "Console", description: "Some games need the extra RAM in the slot at the back. Changing either switches the console off and on.") {
                pick("Region", nil, [("auto", "Whichever the disc is for"), ("japan", "Japanese (NTSC, 60 Hz)"), ("america", "American (NTSC, 60 Hz)"), ("europe", "European (PAL, 50 Hz)")], \.region) { m.hardwareChanged() }
                pick("In the slot at the back", nil, [("none", "Nothing"), ("backup", "Backup memory (512 KB)"), ("ram1", "1 MB of RAM"), ("ram4", "4 MB of RAM")], \.cartridge) { m.hardwareChanged() }
            }
            PreferencesGroup(title: "Discs") {
                toggle("Skip the start screen", "Straight to the game when it’s switched on. (A BIOS of your own always shows its opening.)", \.fastBoot) { m.optionsChanged() }
                pick("Disc speed", "Shorter loading. A few games mind.", [(1, "As it was")] + [2, 4, 8, 16].map { ($0, "\($0)× faster") }, \.discSpeed) { m.optionsChanged() }
            }
            PreferencesGroup(title: "Backup Memory") {
                toggle("Its own for each game", "Otherwise they share the console’s, as they did: it’s small, and it fills up.", \.cardPerGame) { m.insertCards() }
            }
            PreferencesGroup(title: "Running") {
                toggle("Rewind", "Keeps the last minute, to go back to and for the debugger’s backwards steps.", \.rewindEnabled) { m.optionsChanged() }
                toggle("Pause when \(App.name)’s in the background", nil, \.pauseInBackground)
            }
            PreferencesGroup(title: "AI Agents") {
                toggle("Let agents attach", "Programs on this computer, run by you, can work the console with MCP. Changes when \(App.name) next opens.", \.servesAgents)
            }
        }
    }

    private static func picture() -> Widget {
        let volume = Scale(value: s.volume, range: 0...1, step: 0.05) { s.volume = $0; m.applyVolume() }.drawValue(false).size(width: 240).accessibleLabel("Volume")
        return PreferencesPage {
            PreferencesGroup(title: "Picture") {
                pick("Style", nil, DisplayStyle.allCases.map { ($0, $0.name) }, \.displayStyle)
                toggle("Square pixels", "Otherwise the picture’s 4 by 3, as it was on a television.", \.squarePixels)
            }
            PreferencesGroup(title: "Sound") {
                ActionRow("Volume").suffix(volume)
                toggle("Mute", nil, \.muted) { m.applyVolume() }
            }
        }
    }

    private static func controllers() -> Widget {
        let connected = ActionRow("Connected")
        connected.track { let n = InputCenter.shared.names; connected.subtitle = n.isEmpty ? "None: the keyboard is player 1" : n.joined(separator: ", ") }
        let kinds: [PortDevice] = [.pad, .analogue, .mouse, .none]
        let ports: [Widget] = (0..<2).map { i in
            let r = ComboRow("Port \(i + 1)", items: kinds.map(\.name), selected: kinds.firstIndex(of: s.ports[i]) ?? 0) { if s.ports[i] != kinds[$0] { s.ports[i] = kinds[$0]; InputCenter.shared.update() } }
            r.track { r.selected = kinds.firstIndex(of: s.ports[i]) ?? 0 }
            return r
        }
        let speed = Scale(value: s.mouseSpeed, range: 0.25...3, step: 0.05) { s.mouseSpeed = $0 }.drawValue(false).size(width: 200).accessibleLabel("Mouse speed")
        let mouse = ActionRow("Mouse speed", subtitle: "Click the picture to use your mouse in the game; Esc gets it back. The key for Start is the mouse’s Start.").suffix(speed)
        mouse.track { mouse.isVisible = s.ports.contains(.mouse) }
        return PreferencesPage {
            PreferencesGroup(title: "Controllers", description: "The 3D pad has a stick, and triggers that know how far they’re pressed: a few games use them, and some don’t know what it is. Any controller that works with your computer works here: the first is player 1, the second player 2.") { ports; mouse; connected }
            PreferencesGroup(title: "Keyboard", description: "Click a key to change it. Backspace clears it, and Esc leaves it as it was.") { KeyRows.make(KeyAction.allCases) }.headerSuffix(Button("Restore Defaults") { s.keyMap = KeyAction.standard }.style("flat"))
        }
    }

    /// Which BIOS the console has.
    private static func bios() -> Widget {
        let group = PreferencesGroup(title: "The Console’s BIOS", description: "\(App.name)’s own starts discs, does the documented system calls and looks after backup memory. It has a CD player, but no settings screens, and a game that relies on the insides of Sega’s may not start: that needs the real one, which \(App.name) can’t include. If you have a console, you can copy its BIOS to a 512 KB file and add it here. Changing it restarts the console. Programs without a disc always use \(App.name)’s.")
        // (One that's alone would be a square to tick.)
        let none = CheckButton("")
        group.keep(none)
        var rows: [ActionRow] = []
        func list() {
            rows.forEach(group.remove)
            let first = CheckButton("").group(with: none)
            rows = ([("", "\(App.name)’s own", "Free, and written from scratch")] + s.bioses.map { ($0.file, $0.name, $0.file) }).enumerated().map { i, b in
                let c = i == 0 ? first : CheckButton("").group(with: first)
                c.isOn = s.bios == b.0
                c.object.on("toggled") { if c.isOn, s.bios != b.0 { s.bios = b.0; m.biosChanged() } }
                let r = ActionRow(b.1, subtitle: b.2)
                adw_action_row_add_prefix(cast(r.widget), c.accessibleLabel(b.1).align(vertical: GTK_ALIGN_CENTER).widget)
                adw_action_row_set_activatable_widget(cast(r.widget), c.widget)
                return r
            }
            rows.forEach(group.add)
        }
        func add(_ u: URL) { do { try s.addBIOS(u); list(); m.biosChanged() } catch { Ask.tell("The Console’s BIOS", error.localizedDescription) } }
        list()
        let page = PreferencesPage {
            group
            PreferencesGroup { ButtonRow("Add a BIOS…", icon: "list-add-symbolic") { Platform.choose([], "Choose a Saturn’s BIOS: a 512 KB file", add) } }
        }
        page.onDropFiles { u, _, _ in u.first.map(add); return true }
        return page
    }
}

/// Which keys do what, to change.
@MainActor
enum KeyRows {
    private static var s: AppSettings { .shared }
    static func make(_ all: [KeyAction]) -> [Widget] { all.map(row) }
    private static func row(_ a: KeyAction) -> Widget {
        let b = Button().align(vertical: GTK_ALIGN_CENTER).size(width: 130)
        var waiting = false
        func label() {
            let k = s.keyMap.filter { $0.value == a }.keys.sorted().map(KeyAction.keyName)
            b.label = waiting ? "Press a key…" : k.isEmpty ? "—" : k.joined(separator: ", ")
        }
        b.track { label() }
        b.onClicked { waiting = true; b.grabFocus(); label() }
        let keys = KeyController()
        keys.phase(GTK_PHASE_CAPTURE)
        keys.onPressed { _, code, _ in
            guard waiting, let k = PCKeys.macCode(code) else { return false }
            waiting = false
            var m = s.keyMap.filter { $0.value != a }
            if k != 51 { m[k] = a }
            if k != 53 { s.keyMap = m }
            label()
            return true
        }
        b.add(keys)
        let focus = FocusController()
        focus.onLeave { waiting = false; label() }
        b.add(focus)
        return ActionRow(a.name).suffix(b)
    }
}
