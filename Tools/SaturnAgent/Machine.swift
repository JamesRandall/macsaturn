import Foundation
import SaturnKit

/// What agent tools and the debug adapter drive: a console of their own, or the app's.
public protocol AgentMachine: AnyObject {
    /// Uses the console between slices of emulation.
    func use<T>(_ body: @escaping (Saturn) throws -> T) throws -> T
    /// Runs on for up to so many emulated seconds, with this on a port.
    /// Returns why the debugger stopped it, if it did.
    func advance(seconds: Double, input: PadState?, port: Int) throws -> [String: Any]?
    /// The console's its own to run, between calls. (An app can be paused.)
    func setRunning(_ running: Bool) throws
    var isRunning: Bool { get }
    /// Runs at its own speed for as long as `going` says (it’s asked many
    /// times a second), or until it’s stopped. Returns why the debugger did.
    func runOn(while going: () -> Bool) throws -> [String: Any]?
    /// Ends an `advance` early.
    func interrupt()
    /// Puts a disc in, or a program, as the user would. Says what it is.
    func open(_ path: String, restart: Bool) throws -> Any
}

/// A console without a window, which only runs when asked.
public final class HeadlessMachine: AgentMachine, @unchecked Sendable {
    private let saturn: Saturn
    private let lock = NSRecursiveLock()

    /// With someone's own BIOS; or with nothing, MacSaturn's.
    public init(bios: Data = Data()) throws {
        saturn = try Saturn(bios: bios)
        try saturn.command("options", ["fastBoot": true, "cartridge": "ram4"])
    }

    public func use<T>(_ body: @escaping (Saturn) throws -> T) throws -> T {
        lock.lock(); defer { lock.unlock() }
        return try body(saturn)
    }

    /// (From another thread, to stop a long run.)
    private var interrupted = false
    public func interrupt() { interrupted = true }

    public func advance(seconds: Double, input: PadState?, port: Int) throws -> [String: Any]? {
        lock.lock(); defer { lock.unlock() }
        interrupted = false
        if let input { saturn.input(port: port, input) }
        defer { if let input { saturn.input(port: port, PadState(kind: input.kind)) } }
        let end = saturn.now + UInt64(max(0, seconds) * Saturn.hz)
        var sound = [Int16](repeating: 0, count: 8192)
        while saturn.now < end, !interrupted {
            let stop = saturn.run(clocks: min(end - saturn.now, 600_000))
            _ = saturn.takeAudio(&sound)
            if stop == .debugger { return saturn.object("stop_reason") }
        }
        return nil
    }

    public func runOn(while going: () -> Bool) throws -> [String: Any]? {
        var next = Date()
        while going() {
            if let why = try advance(seconds: 1 / 50.0, input: nil, port: 0) { return why }
            next += 1 / 50.0
            let wait = next.timeIntervalSinceNow
            if wait > 0 { Thread.sleep(forTimeInterval: wait) } else if wait < -0.5 { next = Date() }
        }
        return nil
    }

    public func setRunning(_ running: Bool) throws {
        if running { throw SaturnError("This console has no window, so it only runs while a tool runs it: use “run”.") }
    }
    public var isRunning: Bool { false }

    public func open(_ path: String, restart: Bool) throws -> Any {
        let program = try isProgram(path)
        guard restart || !program else { throw SaturnError("That isn’t a disc.") }
        return try use { try $0.command(program ? "load_program" : "insert_disc", ["path": path, "restart": restart]) }
    }
}

/// Something that runs without a disc: an ELF, a raw binary, or source.
public func isProgram(_ path: String) throws -> Bool { try Saturn.command("kind", ["path": path]) as? String == "program" }

public enum AgentPaths {
    #if os(Linux)
    /// The XDG data folder's.
    public static var supportDirectory: String {
        let data = ProcessInfo.processInfo.environment["XDG_DATA_HOME"].flatMap { $0.hasPrefix("/") ? $0 : nil } ?? NSHomeDirectory() + "/.local/share"
        return data + "/MacSaturn"
    }
    #else
    public static var supportDirectory: String { NSHomeDirectory() + "/Library/Application Support/MacSaturn" }
    #endif
}
