import GameController
import SaturnKit
import SwiftUI
import UniformTypeIdentifiers

struct SettingsView: View {
    var body: some View {
        TabView {
            Tab("General", systemImage: "gearshape") { GeneralSettings() }
            Tab("Picture & Sound", systemImage: "tv") { PictureSettings() }
            Tab("Controllers", systemImage: "gamecontroller") { ControllerSettings() }
            Tab("BIOS", systemImage: "memorychip") { BIOSView() }
        }
        .frame(width: 580)
    }
}

private struct GeneralSettings: View {
    @State private var s = AppSettings.shared
    @AppStorage(LaunchScreen.key, store: AppSettings.store) private var launch = LaunchScreen.preference
    var body: some View {
        Form {
            Picker("When MacSaturn opens, show", selection: $launch) { ForEach(LaunchScreen.allCases) { Text($0.title).tag($0) } }
            Section("Console") {
                Picker(selection: $s.region) { Text("Whichever the disc is for").tag("auto"); Text("Japanese (NTSC, 60 Hz)").tag("japan"); Text("American (NTSC, 60 Hz)").tag("america"); Text("European (PAL, 50 Hz)").tag("europe") } label: { Text("Region"); Text("Changing it switches the console off and on.") }
                    .onChange(of: s.region) { Machine.shared.hardwareChanged() }
                Picker(selection: $s.cartridge) { Text("Nothing").tag("none"); Text("Backup memory (512 KB)").tag("backup"); Text("1 MB of RAM").tag("ram1"); Text("4 MB of RAM").tag("ram4") } label: { Text("In the slot at the back"); Text("Some games need the extra RAM. Changing it switches the console off and on.") }
                    .onChange(of: s.cartridge) { Machine.shared.hardwareChanged() }
            }
            Section("Discs") {
                Toggle(isOn: $s.fastBoot) { Text("Skip the start screen"); Text("Straight to the game when it’s switched on. (A BIOS of your own always shows its opening.)") }.onChange(of: s.fastBoot) { Machine.shared.optionsChanged() }
                Picker(selection: $s.discSpeed) { Text("As it was").tag(1); ForEach([2, 4, 8, 16], id: \.self) { Text("\($0)× faster").tag($0) } } label: { Text("Disc speed"); Text("Shorter loading. A few games mind.") }
                    .onChange(of: s.discSpeed) { Machine.shared.optionsChanged() }
            }
            Section("Backup Memory") {
                Toggle(isOn: $s.cardPerGame) { Text("Its own for each game"); Text("Otherwise they share the console’s, as they did: it’s small, and it fills up.") }.onChange(of: s.cardPerGame) { Machine.shared.insertCards() }
            }
            Section("Running") {
                Toggle(isOn: $s.rewindEnabled) { Text("Rewind"); Text("Keeps the last minute, to go back to and for the debugger’s backwards steps.") }.onChange(of: s.rewindEnabled) { Machine.shared.optionsChanged() }
                Toggle("Pause when MacSaturn’s in the background", isOn: $s.pauseInBackground)
            }
            Section("AI Agents") {
                Toggle(isOn: $s.servesAgents) { Text("Let agents attach"); Text("Programs on this Mac, run by you, can work the console with MCP. Changes when MacSaturn next opens.") }
            }
        }.formStyle(.grouped).fixedSize(horizontal: false, vertical: true)
    }
}

struct PictureSettings: View {
    @State private var s = AppSettings.shared
    var body: some View {
        Form {
            Section("Picture") {
                Picker("Style", selection: $s.displayStyle) { ForEach(DisplayStyle.allCases) { Text($0.name).tag($0) } }.pickerStyle(.segmented)
                Toggle(isOn: $s.squarePixels) { Text("Square pixels"); Text("Otherwise the picture’s 4 by 3, as it was on a television.") }
            }
            Section("Sound") {
                Slider(value: $s.volume, in: 0...1) { Text("Volume") } minimumValueLabel: { Image(systemName: "speaker") } maximumValueLabel: { Image(systemName: "speaker.wave.3") }
                    .onChange(of: s.volume) { Machine.shared.applyVolume() }
                Toggle("Mute", isOn: $s.muted).onChange(of: s.muted) { Machine.shared.applyVolume() }
            }
        }.formStyle(.grouped).fixedSize(horizontal: false, vertical: true)
    }
}

struct ControllerSettings: View {
    @State private var s = AppSettings.shared
    @State private var waiting: KeyAction?
    @State private var monitor: Any?
    @State private var connected: [String] = []
    private let columns = [GridItem(.flexible(), spacing: 20), GridItem(.flexible())]

    var body: some View {
        Form {
            Section {
                ForEach(0..<2) { i in
                    Picker("Port \(i + 1)", selection: $s.ports[i]) { ForEach([PortDevice.pad, .analogue, .mouse, .none]) { Text($0.name).tag($0) } }
                        .onChange(of: s.ports[i]) { InputCenter.shared.update() }
                }
                if s.ports.contains(.mouse) { Slider(value: $s.mouseSpeed, in: 0.25...3) { Text("Mouse speed"); Text("Click the picture to use your mouse in the game; Esc gets it back. The key for Start is the mouse’s Start.") } }
                LabeledContent("Connected", value: connected.isEmpty ? "None: the keyboard is player 1" : connected.joined(separator: ", "))
            } header: { Text("Controllers") } footer: { Text("The 3D pad has a stick, and triggers that know how far they’re pressed: a few games use them, and some don’t know what it is. Any controller that works with your Mac works here: the first is player 1, the second player 2.").foregroundStyle(.secondary) }
            Section {
                LazyVGrid(columns: columns, spacing: 6) {
                    ForEach(KeyAction.allCases) { a in
                        HStack {
                            Text(a.name)
                            Spacer()
                            Button(waiting == a ? "Press a key…" : keys(a)) { wait(a) }.frame(minWidth: 90).foregroundStyle(waiting == a ? Color.accentColor : .primary)
                        }.font(.callout)
                    }
                }
            } header: { HStack { Text("Keyboard"); Spacer(); Button("Restore Defaults") { s.keyMap = KeyAction.standard } } } footer: { Text("Delete clears a key.").foregroundStyle(.secondary) }
        }
        .formStyle(.grouped).frame(height: 560)
        .onAppear { list() }
        .onReceive(NotificationCenter.default.publisher(for: .GCControllerDidConnect)) { _ in list() }
        .onReceive(NotificationCenter.default.publisher(for: .GCControllerDidDisconnect)) { _ in list() }
        .onDisappear { stop() }
    }
    private func list() { connected = GCController.controllers().map { $0.vendorName ?? "Controller" } }
    private func keys(_ a: KeyAction) -> String {
        let k = s.keyMap.filter { $0.value == a }.keys.sorted().map(KeyAction.keyName)
        return k.isEmpty ? "—" : k.joined(separator: ", ")
    }
    private func wait(_ a: KeyAction) {
        stop()
        waiting = a
        monitor = NSEvent.addLocalMonitorForEvents(matching: [.keyDown, .flagsChanged]) { e in
            if e.type == .flagsChanged, e.modifierFlags.isDisjoint(with: [.shift, .control, .option]) { return e }
            var m = s.keyMap.filter { $0.value != a }
            if e.keyCode != 51 { m[e.keyCode] = a }
            if e.keyCode != 53 { s.keyMap = m }
            stop()
            return nil
        }
    }
    private func stop() { if let monitor { NSEvent.removeMonitor(monitor) }; monitor = nil; waiting = nil }
}

/// Which BIOS the console has.
struct BIOSView: View {
    @State private var s = AppSettings.shared
    @State private var list: [AppSettings.BIOS] = []
    @State private var error: String?
    var body: some View {
        Form {
            Section {
                Picker("BIOS", selection: Binding(get: { s.bios }, set: { s.bios = $0; Machine.shared.biosChanged() })) {
                    VStack(alignment: .leading) { Text("MacSaturn’s own"); Text("Free, and written from scratch").font(.caption).foregroundStyle(.secondary) }.tag("")
                    ForEach(list) { b in VStack(alignment: .leading) { Text(b.name); Text(b.file).font(.caption).foregroundStyle(.secondary) }.tag(b.file) }
                }.pickerStyle(.radioGroup).labelsHidden()
                Button("Add a BIOS…") { choose() }
                if let error { Text(error).foregroundStyle(.red) }
            } header: { Text("The Console’s BIOS") } footer: {
                Text("MacSaturn’s own starts discs, does the documented system calls and looks after backup memory. It has a CD player, but no settings screens, and a game that relies on the insides of Sega’s may not start: that needs the real one, which MacSaturn can’t include. If you have a console, you can copy its BIOS to a 512 KB file and add it here. Changing it restarts the console. Programs without a disc always use MacSaturn’s.").foregroundStyle(.secondary)
            }
        }
        .formStyle(.grouped).fixedSize(horizontal: false, vertical: true)
        .onAppear { list = s.bioses }
        .dropDestination(for: URL.self) { u, _ in u.first.map(add); return true }
    }
    private func choose() {
        let p = NSOpenPanel()
        p.message = "Choose a Saturn’s BIOS: a 512 KB file"
        if p.runModal() == .OK, let u = p.url { add(u) }
    }
    private func add(_ u: URL) {
        do { try s.addBIOS(u); list = s.bioses; error = nil; Machine.shared.biosChanged() } catch { self.error = error.localizedDescription }
    }
}
