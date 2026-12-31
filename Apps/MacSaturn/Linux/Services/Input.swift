import SaturnKit
import CGtk
import CSDL3
import Foundation
import Observation

/// The keyboard and the computer's game controllers (through SDL), as the console's two pads.
@MainActor @Observable
final class InputCenter {
    static let shared = InputCenter()
    @ObservationIgnored private var keys: Set<UInt16> = []
    @ObservationIgnored private weak var host: EmulatorHost?
    @ObservationIgnored private var pads: [(id: SDL_JoystickID, pad: OpaquePointer)] = []
    /// What the controllers call themselves.
    private(set) var names: [String] = []
    @ObservationIgnored private var mouseButtons: PadButtons = []

    private init() {
        guard SDL.controllers else { return }
        // SDL's events, looked for often enough for a controller.
        g_timeout_add(8, { _ in MainActor.assumeIsolated { InputCenter.shared.look() }; return 1 }, nil)
    }

    private func look() {
        var e = SDL_Event(), changed = false
        while SDL_PollEvent(&e) {
            switch SDL_EventType(rawValue: e.type) {
            case SDL_EVENT_GAMEPAD_ADDED:
                if let p = SDL_OpenGamepad(e.gdevice.which) { pads.append((e.gdevice.which, p)) }
                refresh()
            case SDL_EVENT_GAMEPAD_REMOVED:
                if let i = pads.firstIndex(where: { $0.id == e.gdevice.which }) { SDL_CloseGamepad(pads.remove(at: i).pad) }
                refresh()
            case SDL_EVENT_GAMEPAD_AXIS_MOTION, SDL_EVENT_GAMEPAD_BUTTON_DOWN, SDL_EVENT_GAMEPAD_BUTTON_UP: changed = true
            default: break
            }
        }
        if changed { update() }
    }
    private func refresh() {
        names = pads.map { SDL_GetGamepadName($0.pad).map { String(cString: $0) } ?? "Controller" }
        update()
    }

    func attach(_ h: EmulatorHost?) { host = h; update() }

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
                if pads.indices.contains(n) { read(pads[n].pad, &p) }
                n += 1
            }
            host?.setInput(port, p)
        }
    }

    private func axis(_ p: OpaquePointer, _ a: SDL_GamepadAxis) -> Double { max(-1, Double(SDL_GetGamepadAxis(p, a)) / 32767) }
    private func read(_ g: OpaquePointer, _ p: inout PadState) {
        // By where they are, and not what they're called: A, B and C are along the bottom, and the shoulders finish the top row: X, Y and Z.
        let buttons: [(SDL_GamepadButton, PadButtons)] = [
            (SDL_GAMEPAD_BUTTON_WEST, .a), (SDL_GAMEPAD_BUTTON_SOUTH, .b), (SDL_GAMEPAD_BUTTON_EAST, .c),
            (SDL_GAMEPAD_BUTTON_LEFT_SHOULDER, .x), (SDL_GAMEPAD_BUTTON_NORTH, .y), (SDL_GAMEPAD_BUTTON_RIGHT_SHOULDER, .z), (SDL_GAMEPAD_BUTTON_START, .start),
            (SDL_GAMEPAD_BUTTON_DPAD_UP, .up), (SDL_GAMEPAD_BUTTON_DPAD_DOWN, .down), (SDL_GAMEPAD_BUTTON_DPAD_LEFT, .left), (SDL_GAMEPAD_BUTTON_DPAD_RIGHT, .right),
        ]
        for (b, x) in buttons where SDL_GetGamepadButton(g, b) { p.buttons.insert(x) }
        let l = axis(g, SDL_GAMEPAD_AXIS_LEFT_TRIGGER), r = axis(g, SDL_GAMEPAD_AXIS_RIGHT_TRIGGER)
        if l > 0.25 { p.buttons.insert(.l) }
        if r > 0.25 { p.buttons.insert(.r) }
        // (Down's more, here.)
        let x = axis(g, SDL_GAMEPAD_AXIS_LEFTX), y = axis(g, SDL_GAMEPAD_AXIS_LEFTY)
        if p.kind == .analogue {
            let part = { (v: Double) in UInt8(clamping: Int((v * 127.5 + 128).rounded(.down))) }
            if abs(x) > 0.08 || abs(y) > 0.08 { (p.sticks[0], p.sticks[1]) = (part(x), part(y)) }
            if l > 0 { p.sticks[2] = UInt8(l * 255) }
            if r > 0 { p.sticks[3] = UInt8(r * 255) }
            return
        }
        if x < -0.5 { p.buttons.insert(.left) }
        if x > 0.5 { p.buttons.insert(.right) }
        if y < -0.5 { p.buttons.insert(.up) }
        if y > 0.5 { p.buttons.insert(.down) }
    }
}
