import CSaturn
import Foundation

public typealias JSON = [String: Any]

public struct SaturnError: LocalizedError, Sendable {
    public let message: String
    public init(_ message: String) { self.message = message }
    public var errorDescription: String? { message }
}

public struct Picture: Sendable {
    /// 320 or 352 across, or twice that; 224 to 256 down, or twice that interlaced. All of them fill the same television.
    public var width = 320, height = 224
    /// RGBA, a byte each.
    public var pixels = [UInt32](repeating: 0xFF00_0000, count: 320 * 224)
    public var number: UInt64 = 0
    public init() {}
    /// Lines, whether or not they're interlaced.
    public var lines: Int { height > 300 ? height / 2 : height }
    public static let aspect = 4.0 / 3
}

/// What a controller port has in it.
public enum PortDevice: UInt8, CaseIterable, Sendable, Codable, Identifiable {
    case none, pad, analogue, mouse
    public var id: Self { self }
    /// As the core calls it.
    public var word: String { ["none", "pad", "analogue", "mouse"][Int(rawValue)] }
    public var name: String { ["Nothing", "Control Pad", "3D Control Pad", "Mouse"][Int(rawValue)] }
}

/// A controller's buttons, as the core numbers them.
public struct PadButtons: OptionSet, Sendable, Hashable, Codable {
    public let rawValue: UInt16
    public init(rawValue: UInt16) { self.rawValue = rawValue }
    public static let names = ["", "", "", "l", "z", "y", "x", "r", "b", "c", "a", "start", "up", "down", "left", "right"]
    public init?(name: String) {
        guard !name.isEmpty, let i = Self.names.firstIndex(of: name.lowercased()) else { return nil }
        self.init(rawValue: 1 << UInt16(i))
    }
    public static let l = PadButtons(rawValue: 8), z = PadButtons(rawValue: 0x10), y = PadButtons(rawValue: 0x20), x = PadButtons(rawValue: 0x40), r = PadButtons(rawValue: 0x80)
    public static let b = PadButtons(rawValue: 0x100), c = PadButtons(rawValue: 0x200), a = PadButtons(rawValue: 0x400), start = PadButtons(rawValue: 0x800)
    public static let up = PadButtons(rawValue: 0x1000), down = PadButtons(rawValue: 0x2000), left = PadButtons(rawValue: 0x4000), right = PadButtons(rawValue: 0x8000)
    /// The mouse's four.
    public static let mouseLeft = PadButtons(rawValue: 1), mouseRight = PadButtons(rawValue: 2), mouseMiddle = PadButtons(rawValue: 4), mouseStart = PadButtons(rawValue: 8)
}

public struct PadState: Sendable, Equatable {
    public var kind = PortDevice.pad
    public var buttons: PadButtons = []
    /// The 3D pad's stick, across and down, where 128 is the middle; and its left and right triggers, from 0.
    public var sticks: [UInt8] = [128, 128, 0, 0]
    /// How far a mouse has moved since last time.
    public var dx = 0, dy = 0
    public init(kind: PortDevice = .pad, buttons: PadButtons = [], sticks: [UInt8] = [128, 128, 0, 0], dx: Int = 0, dy: Int = 0) {
        (self.kind, self.buttons, self.sticks, self.dx, self.dy) = (kind, buttons, sticks, dx, dy)
    }
}

/// A console: the Rust core's session. Not thread-safe: use it from one thread at a time.
public final class Saturn: @unchecked Sendable {
    public enum Stop: Int32 { case ran, frame, debugger }
    /// Its clocks, a second: they're what time's counted in.
    public static let hz = Double(SATURN_HZ)
    /// And its sound's.
    public static let soundRate = 44_100.0
    /// The console's own backup memory; and a cartridge's.
    public static let cardSizes = [Int(SATURN_CARD_SIZE), Int(SATURN_CARTRIDGE_SIZE)]
    public static let thumbnailSize = (width: Int(SATURN_THUMB_WIDTH), height: Int(SATURN_THUMB_HEIGHT))
    public static let regions = ["auto", "japan", "america", "europe"]
    public static let cartridges = ["none", "backup", "ram1", "ram4"]

    private let s: OpaquePointer

    /// With someone's own BIOS; or with nothing, MacSaturn's.
    public init(bios: Data = Data()) throws {
        var error: UnsafeMutablePointer<CChar>?
        let made = bios.withUnsafeBytes { saturn_new($0.bindMemory(to: UInt8.self).baseAddress, $0.count, &error) }
        guard let made else { throw SaturnError(Self.take(error) ?? "The console couldn’t start.") }
        s = made
    }

    deinit { saturn_free(s) }

    private static func take(_ p: UnsafeMutablePointer<CChar>?) -> String? {
        guard let p else { return nil }
        defer { saturn_string_free(p) }
        return String(cString: p)
    }

    public func run(clocks: UInt64) -> Stop { Stop(rawValue: saturn_run(s, clocks)) ?? .ran }
    public var now: UInt64 { saturn_now(s) }
    public var refreshRate: Double { saturn_refresh_rate(s) }
    /// Seeking, reading or playing.
    public var driveBusy: Bool { (1...3).contains(saturn_drive(s)) }

    public func picture() -> Picture {
        var p = Picture(), w: UInt32 = 0, h: UInt32 = 0
        guard let px = saturn_frame(s, &w, &h, &p.number), w > 0, h > 0 else { return p }
        p.width = Int(w); p.height = Int(h)
        p.pixels = Array(UnsafeBufferPointer(start: px, count: p.width * p.height))
        return p
    }

    /// Video memory as a picture: "screen", "layer", "sprite", "framebuffer", "cells", "bitmap" or "palette".
    public func picture(of what: String, _ arguments: JSON = [:]) -> (width: Int, height: Int, pixels: [UInt32])? {
        guard let json = try? JSONSerialization.data(withJSONObject: arguments) else { return nil }
        var w: UInt32 = 0, h: UInt32 = 0, n = 0
        guard let p = saturn_picture(s, what, String(decoding: json, as: UTF8.self), &w, &h, &n) else { return nil }
        defer { saturn_bytes_free(p, n) }
        let px = [UInt32](unsafeUninitializedCapacity: n / 4) { b, count in
            memcpy(b.baseAddress!, p, n / 4 * 4)
            count = n / 4
        }
        return (Int(w), Int(h), px)
    }

    /// 44.1 kHz, left and right.
    public func takeAudio(_ buffer: inout [Int16]) -> Int {
        buffer.withUnsafeMutableBufferPointer { saturn_audio(s, $0.baseAddress, $0.count) }
    }

    public func input(port: Int, _ p: PadState) {
        p.sticks.withUnsafeBufferPointer { saturn_input(s, UInt32(port), p.kind.rawValue, p.buttons.rawValue, $0.baseAddress, Int16(clamping: p.dx), Int16(clamping: p.dy)) }
    }

    // MARK: Commands

    private static func command(_ s: OpaquePointer?, _ name: String, _ arguments: JSON) throws -> Any {
        let json = try JSONSerialization.data(withJSONObject: arguments)
        let reply = take(saturn_command(s, name, String(decoding: json, as: UTF8.self))) ?? "{}"
        let r = try JSONSerialization.jsonObject(with: Data(reply.utf8)) as? JSON ?? [:]
        if let e = r["error"] as? String { throw SaturnError(e) }
        return r["ok"] ?? NSNull()
    }

    @discardableResult
    public func command(_ name: String, _ arguments: JSON = [:]) throws -> Any { try Self.command(s, name, arguments) }
    public func object(_ name: String, _ arguments: JSON = [:]) -> JSON { (try? command(name, arguments)) as? JSON ?? [:] }
    public func list(_ name: String, _ arguments: JSON = [:]) -> [JSON] { (try? command(name, arguments)) as? [JSON] ?? [] }
    /// The few commands that don't need a console: "kind", "disc", "disc_files", "extract", "build", "bios", "buttons", and those for backup memory's files.
    @discardableResult
    public static func command(_ name: String, _ arguments: JSON = [:]) throws -> Any { try command(nil, name, arguments) }

    /// Memory as the processors see it, but without setting anything off.
    public func peek(_ address: UInt32, _ count: Int) -> [UInt8] {
        var b = [UInt8](repeating: 0, count: count)
        saturn_peek(s, address, &b, count)
        return b
    }
    @discardableResult
    public func poke(_ address: UInt32, _ bytes: [UInt8]) -> Bool { saturn_poke(s, address, bytes, bytes.count) }

    // MARK: States, and backup memory

    private func data(_ get: (UnsafeMutablePointer<Int>) -> UnsafeMutablePointer<UInt8>?) -> Data {
        var n = 0
        guard let p = get(&n) else { return Data() }
        defer { saturn_bytes_free(p, n) }
        return Data(bytes: p, count: n)
    }
    public func saveState() -> Data { data { saturn_save_state(s, $0) } }
    public func loadState(_ d: Data) throws {
        let e = d.withUnsafeBytes { saturn_load_state(s, $0.bindMemory(to: UInt8.self).baseAddress, $0.count) }
        if let e = Self.take(e) { throw SaturnError(e) }
    }
    /// The console's own (slot 0), or a cartridge's (1), which nil takes out.
    @discardableResult
    public func insertCard(_ slot: Int, _ data: Data?) -> Bool {
        (data ?? Data()).withUnsafeBytes { saturn_insert_card(s, UInt32(slot), $0.bindMemory(to: UInt8.self).baseAddress, $0.count) }
    }
    public func cardWrites(_ slot: Int) -> UInt64 { saturn_card_writes(s, UInt32(slot)) }
    /// Nil if there's no such cartridge in.
    public func card(_ slot: Int) -> Data? { let d = data { saturn_card(s, UInt32(slot), $0) }; return d.isEmpty ? nil : d }

    public func thumbnail(_ index: Int) -> (at: UInt64, pixels: [UInt32]) {
        var p = [UInt32](repeating: 0, count: Self.thumbnailSize.width * Self.thumbnailSize.height)
        return (saturn_thumbnail(s, index, &p), p)
    }
}
