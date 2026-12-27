import Foundation
import SaturnAgent
import SaturnKit

let help = """
macsaturn-mcp: MacSaturn for AI agents (MCP) and editors (DAP), over standard input and output.

  macsaturn-mcp --attach        Drive the console in the MacSaturn window (the app must be open)
  macsaturn-mcp                 Drive a console of its own, without a window
  macsaturn-mcp --dap           Be a debug adapter, for VS Code and other editors
  macsaturn-mcp --dap --attach  …debugging in the MacSaturn window
  macsaturn-mcp --bios FILE     …with this BIOS in its own console, instead of MacSaturn’s
"""

var arguments = Array(CommandLine.arguments.dropFirst())
func fail(_ s: String) -> Never { FileHandle.standardError.write(Data((s + "\n").utf8)); exit(1) }
var bios = Data()
if let i = arguments.firstIndex(of: "--bios") {
    guard i + 1 < arguments.count, let d = FileManager.default.contents(atPath: arguments[i + 1]) else { fail("Can’t read the BIOS.") }
    bios = d
    arguments.removeSubrange(i...i + 1)
}

if arguments.contains("--help") || arguments.contains("-h") {
    print(help)
} else if let odd = arguments.first(where: { !["--attach", "--dap"].contains($0) }) {
    fail("There’s no “\(odd)” option.\n\n\(help)")
} else if arguments.contains("--attach"), arguments.contains("--dap") {
    do { try DAPRelay.run() } catch { fail(error.localizedDescription) }
} else if arguments.contains("--attach") {
    MCPServer(tools: AppConnection(), instructions: agentInstructions).run()
} else {
    do {
        let machine = try HeadlessMachine(bios: bios)
        if arguments.contains("--dap") { DAPServer(machine: machine).run() } else { MCPServer(tools: SaturnTools(machine: machine), instructions: agentInstructions).run() }
    } catch { fail(error.localizedDescription) }
}
