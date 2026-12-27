import Foundation
import SaturnKit
import Testing
@testable import SaturnAgent

private let root = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
private let ringbreak = root.appendingPathComponent("resources/programs/Ringbreak.s").path

private func tools(_ open: Bool = true) throws -> SaturnTools {
    let t = SaturnTools(machine: try HeadlessMachine())
    if open { #expect(t.call("open", ["path": ringbreak])["isError"] == nil) }
    return t
}
private func text(_ r: [String: Any]) -> String {
    (r["content"] as? [[String: Any]] ?? []).compactMap { $0["text"] as? String }.joined()
}

@Test func everyToolHasAGoodSchema() throws {
    let l = try tools(false).toolList
    #expect(Set(l.map { $0["name"] as! String }).count == l.count)
    #expect(JSONSerialization.isValidJSONObject(l))
    for t in l {
        let s = t["inputSchema"] as! [String: Any], p = s["properties"] as! [String: Any]
        for r in s["required"] as! [String] { #expect(p[r] != nil, "\(t["name"]!) requires \(r)") }
    }
}

@Test func debugsAProgram() throws {
    let t = try tools()
    #expect(text(t.call("run", ["seconds": 1.007])).contains("frame"))
    // A little loop in memory, that counts in R0.
    #expect(t.call("assemble", ["address": "0x06080000", "source": "mov #0,r0\nloop: add #1,r0\nbra loop\nnop", "write": true])["isError"] == nil)
    _ = t.call("add_symbol", ["name": "counting", "address": 0x0608_0002])
    _ = t.call("set_register", ["name": "pc", "value": "0x06080000"])
    _ = t.call("add_breakpoint", ["address": "counting", "condition": "r0 == 9"])
    let r = text(t.call("continue", [:]))
    #expect(r.contains("counting"), "\(r)")
    #expect(text(t.call("evaluate", ["expression": "r0"])).contains("9"))
    #expect(text(t.call("disassemble", ["count": 1])).contains("add"))
    #expect(t.call("step_back", ["count": 3])["isError"] == nil)
    #expect(text(t.call("evaluate", ["expression": "r0"])).contains("8"))
    let shot = (t.call("screenshot", [:])["content"] as! [[String: Any]])[0]
    #expect(Data(base64Encoded: shot["data"] as! String)!.starts(with: [0x89, 0x50, 0x4E, 0x47]))
}

@Test func mistakesAreExplained() throws {
    let t = try tools()
    for (n, a) in [("nope", [:]), ("press", ["buttons": ["fire"]]), ("open", [:]), ("open", ["path": "/nowhere.cue"]), ("evaluate", ["expression": "1 +"])] as [(String, [String: Any])] {
        let r = t.call(n, a)
        #expect(r["isError"] as? Bool == true && !text(r).isEmpty, "\(n)")
    }
}

@Test func thereAreTwoProcessors() throws {
    let t = try tools()
    #expect(text(t.call("follow", ["cpu": "slave"])).lowercased().contains("slave"))
    #expect(text(t.call("disassemble", ["cpu": "sound", "count": 4])).count > 20)
    #expect(t.call("follow", ["cpu": "third"])["isError"] as? Bool == true)
}
