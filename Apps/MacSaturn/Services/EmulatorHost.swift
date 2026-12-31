import Foundation
import SaturnAgent
import SaturnKit
#if os(macOS)
import QuartzCore
#endif

/// Runs the console on its own thread. Everything else talks to it with
/// `send` and `ask`, whose closures run there between slices of emulation,
/// and reads what it publishes under a lock.
final class EmulatorHost: @unchecked Sendable {
    struct Published {
        var picture = Picture()
        var now: UInt64 = 0
        var driveBusy = false
        /// A processor’s met something it couldn’t do.
        var crashed = false
        /// Each backup memory's just been written to.
        var cardBusy = [false, false]
        /// Of real time, lately.
        var speed = 0.0
        var refresh = 60.0
    }

    let audio = AudioOutput()
    private let condition = NSCondition()
    private var commands: [(Saturn) -> Void] = []
    private var state = Published()
    private var stopping = false
    private var paused = false
    private var unlimited = false
    private var inputs = [PadState(), PadState()]
    /// How far the mouse has gone, and hasn't been told of.
    private var moved = [(0.0, 0.0), (0.0, 0.0)]
    private var agentInput: (port: Int, pad: PadState)?
    private var agentMoved = false
    private var agentRun: (end: UInt64, done: ([String: Any]?) -> Void)?
    private var recorder: VideoRecorder?
    private var ended = false
    /// Why the debugger stopped it, until it goes on.
    private var stopped: [String: Any]?

    /// Called on the emulation thread. The first has whether an agent was running it.
    var onStop: (([String: Any], Bool) -> Void)?
    var onCardWritten: ((Int) -> Void)?
    private var hz: Double { Saturn.hz }
    /// Otherwise macOS slows it right down when its windows are covered and it's making no sound: and an agent may be using it.
    private let activity = ProcessInfo.processInfo.beginActivity(options: .userInitiatedAllowingIdleSystemSleep, reason: "The console’s on")

    init(saturn: Saturn) {
        let t = Thread { [self] in loop(saturn) }
        t.name = "MacSaturn console"
        t.stackSize = 4 << 20
        t.qualityOfService = .userInteractive
        t.start()
        if !AppSettings.isSelfTest { audio.start() }
    }

    // MARK: From other threads

    var published: Published { condition.lock(); defer { condition.unlock() }; return state }

    /// Says whether it'll be done: it won't once it's been switched off.
    @discardableResult func send(_ body: @escaping (Saturn) -> Void) -> Bool {
        condition.lock()
        defer { condition.unlock() }
        guard !ended else { return false }
        commands.append(body)
        condition.signal()
        return true
    }
    private static let off = SaturnError("The console’s been switched off.")
    /// Waits for the answer: not from the emulation thread.
    func ask<T>(_ body: @escaping (Saturn) throws -> T) throws -> T {
        let done = DispatchSemaphore(value: 0)
        var r: Result<T, Error>!
        guard send({ s in r = Result { try body(s) }; done.signal() }) else { throw Self.off }
        done.wait()
        return try r.get()
    }
    func answer<T: Sendable>(_ body: @escaping @Sendable (Saturn) throws -> T) async throws -> T {
        try await withCheckedThrowingContinuation { c in
            if !send({ s in c.resume(with: Result { try body(s) }) }) { c.resume(throwing: Self.off) }
        }
    }

    var isPaused: Bool {
        get { condition.lock(); defer { condition.unlock() }; return paused }
        set { condition.lock(); paused = newValue; if !newValue { stopped = nil }; condition.signal(); condition.unlock() }
    }
    /// Whether it's stopped, and why if the debugger did it.
    var stop: (Bool, [String: Any]?) { condition.lock(); defer { condition.unlock() }; return (paused, stopped) }
    var isUnlimited: Bool {
        get { condition.lock(); defer { condition.unlock() }; return unlimited }
        set { condition.lock(); unlimited = newValue; condition.unlock() }
    }
    func setInput(_ port: Int, _ p: PadState) { condition.lock(); inputs[port] = p; condition.unlock() }
    func moveMouse(_ port: Int, dx: Double, dy: Double) { condition.lock(); moved[port].0 += dx; moved[port].1 += dy; condition.unlock() }
    func setRecorder(_ r: VideoRecorder?) { condition.lock(); recorder = r; condition.unlock() }

    func shutDown() {
        condition.lock()
        stopping = true
        condition.signal()
        while !ended { condition.wait() }
        condition.unlock()
        audio.stop()
        ProcessInfo.processInfo.endActivity(activity)
    }

    /// Runs for an agent: for so long, with its buttons, whether or not it was paused; then as before.
    func advance(seconds: Double, input: PadState?, port: Int) -> [String: Any]? {
        let done = DispatchSemaphore(value: 0)
        var why: [String: Any]?
        let sent = send { [self] s in
            condition.lock()
            agentInput = input.map { (port, $0) }
            agentMoved = false
            agentRun = (s.now + UInt64(seconds * hz), { why = $0; done.signal() })
            condition.unlock()
        }
        if sent { done.wait() }
        return why
    }

    private func finishAgentRun(_ why: [String: Any]?) {
        condition.lock()
        let r = agentRun
        agentRun = nil
        agentInput = nil
        condition.unlock()
        r?.done(why)
    }

    // MARK: The emulation thread

    private func loop(_ s: Saturn) {
        var sound = [Int16](repeating: 0, count: 16384)
        // Backup memory's saved a moment after it's stopped changing.
        var writes = [s.cardWrites(0), s.cardWrites(1)], changed = [0.0, 0.0], unsaved = [false, false]
        func look() {
            for i in 0..<2 { let w = s.cardWrites(i); if w != writes[i] { writes[i] = w; unsaved[i] = true; changed[i] = CACurrentMediaTime() } }
        }
        func save(after: Double = 0) {
            for i in 0..<2 where unsaved[i] && CACurrentMediaTime() - changed[i] >= after { unsaved[i] = false; onCardWritten?(i) }
        }
        var due = CACurrentMediaTime(), last = s.now
        var measured = (wall: due, cycles: last)
        publish(s, fresh: true)
        while true {
            condition.lock()
            while commands.isEmpty, !stopping, paused, agentRun == nil {
                condition.unlock()
                // (Saved games are safe even if it's never resumed.)
                look()
                save()
                condition.lock()
                if commands.isEmpty, !stopping, paused, agentRun == nil { condition.wait() }
                due = CACurrentMediaTime()
            }
            let todo = commands
            commands.removeAll()
            let (stop, still, fast) = (stopping, paused && agentRun == nil, unlimited)
            let held = agentInput
            let pads = inputs
            condition.unlock()
            for c in todo { c(s) }
            if stop {
                look()
                save()
                // Whoever asked while it was finishing gets an answer; and after that, nobody can ask.
                while true {
                    condition.lock()
                    let late = commands
                    commands.removeAll()
                    if late.isEmpty { ended = true; condition.broadcast() }
                    condition.unlock()
                    if late.isEmpty { break }
                    for c in late { c(s) }
                }
                finishAgentRun(nil)
                return
            }
            if still {
                if !todo.isEmpty { publish(s, fresh: true) }
                continue
            }
            if !todo.isEmpty { condition.lock(); let again = !commands.isEmpty; condition.unlock(); if again { continue } }

            for port in 0..<2 {
                var p = held?.port == port ? held!.pad : pads[port]
                if p.kind == .mouse {
                    condition.lock()
                    if held?.port == port {
                        // (An agent's move is made once.)
                        if agentMoved { (p.dx, p.dy) = (0, 0) }
                        agentMoved = true
                    } else {
                        (p.dx, p.dy) = (Int(moved[port].0.rounded(.towardZero)), Int(moved[port].1.rounded(.towardZero)))
                        moved[port].0 -= Double(p.dx)
                        moved[port].1 -= Double(p.dy)
                    }
                    condition.unlock()
                }
                s.input(port: port, p)
            }
            // (A state that's been loaded, or a rewind, is a jump: not time to be waited for.)
            measured.cycles = measured.cycles &+ (s.now &- last)
            last = s.now
            let before = s.now
            var budget: UInt64 = 600_000
            condition.lock(); let run = agentRun; condition.unlock()
            if let run { budget = min(budget, run.end > before ? run.end - before : 1) }
            let why = s.run(clocks: budget)

            let n = s.takeAudio(&sound)
            condition.lock(); let recorder = self.recorder; condition.unlock()
            if n > 0 {
                sound.withUnsafeBufferPointer { b in
                    let b = UnsafeBufferPointer(rebasing: b[0..<n])
                    if !fast { audio.push(b) }
                    recorder?.add(sound: b)
                }
            }
            publish(s, fresh: why != .ran)
            if why == .frame, let recorder { recorder.add(published.picture, at: s.now) }
            let t = CACurrentMediaTime()
            look()
            save(after: 0.5)
            condition.lock(); state.cardBusy = changed.map { t - $0 < 0.6 }; condition.unlock()

            if why == .debugger {
                let reason = s.object("stop_reason")
                condition.lock(); paused = true; stopped = reason; let agent = agentRun != nil; condition.unlock()
                if agent { finishAgentRun(reason) }
                onStop?(reason, agent)
                continue
            }
            if let run, s.now >= run.end { finishAgentRun(nil) }

            // Keeping time: by the clock, leaning on how much sound is waiting.
            if t - measured.wall > 0.5 {
                let speed = Double(s.now &- measured.cycles) / hz / (t - measured.wall)
                let crashed = s.object("status")["crashed"] as? Bool ?? false
                condition.lock(); state.speed = speed; state.crashed = crashed; condition.unlock()
                measured = (t, s.now)
            }
            if fast { due = t; last = s.now; continue }
            var step = Double(s.now &- last) / hz
            last = s.now
            if audio.started { step *= 1 + min(0.01, max(-0.01, (audio.waiting - 0.07) * 0.2)) }
            due += step
            let wait = due - CACurrentMediaTime()
            if wait > 0.0005 { Thread.sleep(forTimeInterval: wait) } else if wait < -0.25 { due = CACurrentMediaTime() }
        }
    }

    private func publish(_ s: Saturn, fresh: Bool) {
        let p = fresh ? s.picture() : nil
        condition.lock(); defer { condition.unlock() }
        if let p { state.picture = p }
        state.now = s.now
        state.driveBusy = s.driveBusy
        state.refresh = s.refreshRate
    }
}
