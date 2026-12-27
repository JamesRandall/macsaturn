import AppKit
import Carbon.HIToolbox
import GameController
import SaturnKit

/// What a key does.
enum KeyAction: String, CaseIterable, Identifiable, Codable {
    case up, down, left, right, a, b, c, x, y, z, l, r, start
    var id: String { rawValue }
    var button: PadButtons { PadButtons(name: rawValue)! }
    var name: String {
        switch self {
        case .up, .down, .left, .right: "D-pad \(rawValue)"
        case .start: "Start"
        case .l, .r: "\(rawValue.uppercased()) trigger"
        default: rawValue.uppercased()
        }
    }

    /// Two rows of three, as they are on the pad, with the triggers above.
    static let standard: [UInt16: KeyAction] = {
        let l: [(Int, KeyAction)] = [
            (kVK_UpArrow, .up), (kVK_DownArrow, .down), (kVK_LeftArrow, .left), (kVK_RightArrow, .right), (kVK_ANSI_Z, .a), (kVK_ANSI_X, .b),
            (kVK_ANSI_C, .c), (kVK_ANSI_A, .x), (kVK_ANSI_S, .y), (kVK_ANSI_D, .z), (kVK_ANSI_Q, .l), (kVK_ANSI_W, .r), (kVK_Return, .start),
        ]
        return Dictionary(uniqueKeysWithValues: l.map { (UInt16($0.0), $0.1) })
    }()

    static func load() -> [UInt16: KeyAction] {
        guard let d = AppSettings.store.data(forKey: "keyMap"), let m = try? JSONDecoder().decode([UInt16: KeyAction].self, from: d) else { return standard }
        return m
    }
    static func save(_ m: [UInt16: KeyAction]) { AppSettings.store.set(try? JSONEncoder().encode(m), forKey: "keyMap") }

    static func keyName(_ code: UInt16) -> String {
        let named: [Int: String] = [
            kVK_UpArrow: "↑", kVK_DownArrow: "↓", kVK_LeftArrow: "←", kVK_RightArrow: "→", kVK_Return: "Return", kVK_Space: "Space", kVK_Tab: "Tab",
            kVK_Delete: "Delete", kVK_Escape: "Esc", kVK_Shift: "Shift", kVK_RightShift: "Right Shift", kVK_Control: "Control", kVK_Option: "Option",
            kVK_RightOption: "Right Option", kVK_ANSI_KeypadEnter: "Enter",
        ]
        if let n = named[Int(code)] { return n }
        guard let source = TISCopyCurrentASCIICapableKeyboardLayoutInputSource()?.takeRetainedValue(),
              let p = TISGetInputSourceProperty(source, kTISPropertyUnicodeKeyLayoutData) else { return "Key \(code)" }
        let data = Unmanaged<CFData>.fromOpaque(p).takeUnretainedValue() as Data
        var dead: UInt32 = 0, n = 0, chars = [UniChar](repeating: 0, count: 4)
        data.withUnsafeBytes {
            _ = UCKeyTranslate($0.bindMemory(to: UCKeyboardLayout.self).baseAddress!, code, UInt16(kUCKeyActionDisplay), 0, UInt32(LMGetKbdType()),
                               OptionBits(kUCKeyTranslateNoDeadKeysBit), &dead, 4, &n, &chars)
        }
        let s = String(utf16CodeUnits: chars, count: n).uppercased()
        return s.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ? "Key \(code)" : s
    }
}

/// The keyboard and the Mac's game controllers, as the console's two pads.
@MainActor
final class InputCenter {
    static let shared = InputCenter()
    private var keys: Set<UInt16> = []
    private weak var host: EmulatorHost?
    private(set) var controllers: [GCController] = []
    private var mouseButtons: PadButtons = []

    private init() {
        for n in [Notification.Name.GCControllerDidConnect, .GCControllerDidDisconnect] {
            NotificationCenter.default.addObserver(forName: n, object: nil, queue: .main) { _ in MainActor.assumeIsolated { InputCenter.shared.refresh() } }
        }
        refresh()
    }

    func attach(_ h: EmulatorHost?) { host = h; update() }

    private func refresh() {
        controllers = GCController.controllers().filter { $0.extendedGamepad != nil }
        for c in controllers {
            c.extendedGamepad?.valueChangedHandler = { _, _ in MainActor.assumeIsolated { InputCenter.shared.update() } }
        }
        update()
    }

    func key(_ code: UInt16, down: Bool) -> Bool {
        guard AppSettings.shared.keyMap[code] != nil else { return false }
        if down { keys.insert(code) } else { keys.remove(code) }
        update()
        return true
    }
    func releaseKeys() { keys.removeAll(); mouseButtons = []; update() }

    // The mouse, for whichever port has one.
    var hasMouse: Bool { AppSettings.shared.ports.contains(.mouse) }
    func mouse(_ b: PadButtons, down: Bool) {
        if down { mouseButtons.insert(b) } else { mouseButtons.remove(b) }
        update()
    }
    func mouseMoved(dx: Double, dy: Double) {
        guard let port = AppSettings.shared.ports.firstIndex(of: .mouse) else { return }
        let s = AppSettings.shared.mouseSpeed
        host?.moveMouse(port, dx: dx * s, dy: dy * s)
    }

    func update() {
        let s = AppSettings.shared
        // The first controller's for the first port with a pad in, along with the keyboard.
        var n = 0
        for port in 0..<2 {
            var p = PadState(kind: s.ports[port])
            switch p.kind {
            case .none: break
            case .mouse:
                p.buttons = mouseButtons
                // (Its fourth button is the keyboard's Start.)
                if keys.contains(where: { s.keyMap[$0] == .start }) { p.buttons.insert(.mouseStart) }
            case .pad, .analogue:
                if n == 0 { for k in keys { if let a = s.keyMap[k] { p.buttons.insert(a.button) } } }
                if p.kind == .analogue {
                    // (Without a stick, the arrows push it all the way.)
                    let push = { (less: PadButtons, more: PadButtons) -> UInt8 in p.buttons.contains(less) ? 0 : p.buttons.contains(more) ? 255 : 128 }
                    p.sticks = [push(.left, .right), push(.up, .down), p.buttons.contains(.l) ? 255 : 0, p.buttons.contains(.r) ? 255 : 0]
                }
                if controllers.indices.contains(n), let g = controllers[n].extendedGamepad { read(g, &p) }
                n += 1
            }
            host?.setInput(port, p)
        }
    }

    private func read(_ g: GCExtendedGamepad, _ p: inout PadState) {
        // A, B and C are along the bottom, and the shoulders finish the top row: X, Y and Z.
        let buttons: [(GCControllerButtonInput?, PadButtons)] = [
            (g.buttonX, .a), (g.buttonA, .b), (g.buttonB, .c), (g.leftShoulder, .x), (g.buttonY, .y), (g.rightShoulder, .z), (g.leftTrigger, .l), (g.rightTrigger, .r),
            (g.buttonMenu, .start), (g.dpad.up, .up), (g.dpad.down, .down), (g.dpad.left, .left), (g.dpad.right, .right),
        ]
        for (b, x) in buttons where b?.isPressed == true { p.buttons.insert(x) }
        let l = g.leftThumbstick
        if p.kind == .analogue {
            let part = { (v: Float) in UInt8(clamping: Int((v * 127.5 + 128).rounded(.down))) }
            if abs(l.xAxis.value) > 0.08 || abs(l.yAxis.value) > 0.08 { (p.sticks[0], p.sticks[1]) = (part(l.xAxis.value), part(-l.yAxis.value)) }
            if g.leftTrigger.value > 0 { p.sticks[2] = UInt8(g.leftTrigger.value * 255) }
            if g.rightTrigger.value > 0 { p.sticks[3] = UInt8(g.rightTrigger.value * 255) }
            return
        }
        if l.xAxis.value < -0.5 { p.buttons.insert(.left) }
        if l.xAxis.value > 0.5 { p.buttons.insert(.right) }
        if l.yAxis.value > 0.5 { p.buttons.insert(.up) }
        if l.yAxis.value < -0.5 { p.buttons.insert(.down) }
    }
}
