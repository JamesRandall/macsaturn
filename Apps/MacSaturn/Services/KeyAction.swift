import SaturnKit
import Foundation
#if os(macOS)
import Carbon.HIToolbox
#endif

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
}
