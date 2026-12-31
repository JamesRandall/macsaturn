# MacSaturn

A Sega Saturn emulator for the Mac and Linux: a Rust core with a native app for each (SwiftUI and Metal, or GTK 4 and libadwaita), a Game Library, a debugger that steps backwards, and an MCP server for AI agents.

![The welcome screen](docs/welcome.jpg)

It comes with a BIOS of its own, written from scratch, so it works as it is, and with three small programs, so there's something to run. It doesn't come with games: use discs you own.

MacSaturn is a sibling of the [Acorn Playground](https://acornplayground.org) emulators, and is built the way they are:

- **[MacBeeb](https://github.com/acorn-playground/macbeeb)**: the BBC Micro
- **[MacElk](https://github.com/acorn-playground/macelk)**: the Acorn Electron
- **[MacArch](https://github.com/acorn-playground/macarch)**: the Acorn Archimedes

You can try all three in your browser at [acornplayground.org](https://acornplayground.org).

## Build and run

You need macOS 26, Xcode 26 and Rust (`rustup`, with the `aarch64-apple-darwin` target, and `x86_64-apple-darwin` for universal builds).

```sh
scripts/build-app.sh && open build/MacSaturn.app
DEV=1 scripts/build-app.sh      # while working on it: quicker
```

`scripts/release.sh` makes a signed and notarised release.

### On Linux

MacSaturn is a GNOME app on Linux, with the same core, library, debugger and agent tools. Releases have a `.deb` for Ubuntu and Debian (26.04's libraries or later) and a `.tar.xz` with an installer for others, for Intel and Arm. To build it you need Swift 6.2, Rust, GTK 4 and libadwaita:

```sh
scripts/linux-deps.sh           # what it builds against
scripts/install-linux.sh        # builds it, and installs it in ~/.local
```

Shortcuts use Ctrl where this page has ⌘. [docs/linux.md](docs/linux.md) has the rest.

## The app

![Ringrise, one of the programs that come with it](docs/console.jpg)

- **Welcome screen**, with ways into the console, the library and the debugger. Choose what opens first at its foot.
- **Discs**: CUE and BIN, CHD, ISO, CCD and MDS, zipped or not. **Programs**: ELF, and **source**: `.s` files are assembled and run. Open one, drop it on the window, or double-click it in the Finder. (`macsaturn-cli` and agents can run raw binaries too, at `0x06004000`.)
- **Game Library** (⌘L): drag in discs or whole folders. They stay where they are. Covers are yours to choose. The Saturn Classics shelf is a Top 25 that lights up as you add your own.
- **States**: Quick Save ⌘S, Quick Load ⌥⌘S, four slots, or files. Games continue where you left them.
- **Backup memory** (⇧⌘M): the console's own and a cartridge's, kept as files, or one for each game. Copy saves in and out as `.bup` files.
- **The slot at the back**: backup memory, or 1 or 4 MB of RAM.
- **Rewind** (⌘Z, or ⌥⌘Z for the timeline) over the last minute.
- **Controllers**: anything that works with your Mac, for two players, as the pad or the 3D pad. Or the keyboard: arrows, Z, X and C are A, B and C, A, S and D are X, Y and Z, Q and W the triggers, Return Start. Change them in Settings. Your mouse can be the console's.
- Japanese, American and European consoles, chosen by the disc or by you; sharp, smooth or CRT display, screenshots, movies, faster discs, full speed.

## The BIOS

MacSaturn's own BIOS (`core/src/bios.s`, and `bios.rs`) starts discs and programs, does the system calls that the programmers' manuals describe (interrupts and their masks, semaphores, changing the clock, the SCU, and the backup memory library), and has a start screen and a CD player. It skips the security code on discs, and includes none of Sega's.

It has no settings screens, no Video CD, and nothing at the addresses inside Sega's that aren't documented, so a game that relies on those won't work with it. For that, add a copy of your own console's (512 KB) in Settings ▸ BIOS, or with `--bios` to the command line tools. It's known by its hash, and a save state remembers which it had.

## The debugger (⌘D)

![The debugger, stopped in one of the programs](docs/debugger.png)

Disassembly with your source lines, for either SH-2, and for the sound 68000 and the SCU's DSP; an editor for every kind of memory; registers, the call stack and the hardware. Breakpoints on code, reads, writes, interrupts, crashes and lines of the picture, for one processor or both, with conditions, counts, and messages instead of stopping. Step over F6, into F7, out F8, a frame F9, **back ⇧F7**, and run backwards to a breakpoint ⇧F5. Trace, profile, and change instructions as it runs.

**Video Memory** (⇧⌘D) shows VDP2's layers, VDP1's commands one by one, both frame buffers, characters and colours. **Hardware** (⌥⌘D) shows the registers, layers to hide, the 32 sounds (click one to silence it), interrupts, DMA, and the drive.

Expressions work wherever an address does: `r4 + 8`, `w[0x25F80004]`, `main`. Symbols come from the assembler, a C compiler's ELF file, or a plain list.

**VS Code**: `Tools/vscode` is an extension that debugs in the app's window. Any editor with DAP can use `macsaturn-mcp --dap --attach`.

**Writing something**: start with `resources/programs/Hello.s`. The assembler's syntax is much like GNU's, with literal pools (`mov.l =value,r0`), macros and includes. `macsaturn-cli build Hello.s Hello.iso` makes a disc of it, that starts in MacSaturn. (A real console would also want Sega's security code on it.)

## AI agents (MCP)

MCP ▸ Connect an AI Agent… has the command for Claude Code or Codex. With `--attach` agents use the console in the window as you watch, and the Activity Log shows what they did; without it, `macsaturn-mcp` has a hidden one of its own. There are tools to play, look, search memory, set breakpoints, step, patch, trace and profile.

## Layout

| | |
|---|---|
| `core/` | The console, in Rust: the SH-2s with their caches and on-chip parts, SCU and DSP, SMPC, VDP1, VDP2, SCSP and its 68000, the CD block, cartridges, our BIOS; rewind, debugger, assembler, symbols. `session.rs` puts them behind named commands |
| `ffi/` | The C interface Swift uses |
| `cli/` | `macsaturn-cli`: runs, inspects, builds and measures without a window |
| `resources/programs/` | Hello, Ringrise and Ringbreak, in SH-2 source |
| `Apps/SaturnKit` | Swift over the C interface |
| `Apps/MacSaturn` | The app; its Linux interface is in `Linux/` |
| `Apps/System` | The libraries it uses on Linux |
| `Tools/SaturnAgent`, `Tools/macsaturn-mcp` | MCP and DAP |

The core is deterministic: the same input gives the same machine to the cycle, which is what makes rewind and stepping backwards work. There's no recompiler. On an M1 Max it runs our programs and three homebrew games at 2.5 to 11 times full speed (the slowest in high resolution, 704 by 480), and as WebAssembly, in Node, at 1.5 to 3 times.

## Tests

```sh
cargo test --profile quick                    # the core
swift test                                    # the agent tools (after scripts/build-core.sh)
Tests/scripts/agents.py mcp build/MacSaturn.app/Contents/MacOS/macsaturn-mcp resources/programs/Ringbreak.s
Tests/scripts/agents.py dap build/MacSaturn.app/Contents/MacOS/macsaturn-mcp resources/programs/Ringbreak.s
Tests/scripts/selftest.sh FOLDER              # the app
Tests/scripts/wasm.mjs WEBSITE                 # the WebAssembly build (after scripts/build-wasm.sh)
```

`selftest.sh` goes through the app's windows, and leaves pictures and `results.txt` in the folder. It keeps its settings and files apart from yours.

The core's own tests are written from public documentation, and cover each chip, our BIOS's calls, both processors together, stepping and going back, states and discs. Besides those:

- **SH-2**: there's no public suite for it, so it's checked against SingleStepTests' SH-4 one, where the two processors agree: all 66,500 cases in 133 of its 233 files. The rest are for instructions the SH-2 hasn't got, or that differ. Set `SST_SH4` to its folder. That says nothing of time, or of the SH-2's own `mac` and divider, which only our own tests cover.
- **68000**: all 317,500 cases in 127 files of SingleStepTests' m68000 suite, for registers, memory, each bus access and time. Set `SST_68000` to its `v1` folder.
- **Homebrew**: Twelve Snakes, Disasteroids, Flicky's Flock, Save Game Copier and a minesweeper in high resolution start from their discs, and look right by eye. A test card in 480 lines shows its grid but not its words, and we don't know whose fault that is.

## What it doesn't do yet

- VDP2's memory access patterns: a layer's drawn even where a real console wouldn't have had time to fetch it.
- Exact timing of the two processors, the SCU and VDP1 getting in each other's way on the bus.
- The MPEG card, multitaps, light guns, the modem and the keyboard.
- Breakpoints on the sound 68000 and the DSP: they can only be looked at.

## Thanks

To the authors of [SingleStepTests](https://github.com/SingleStepTests), of [libyaul](https://github.com/yaul-org/libyaul), whose headers and examples explain so much, and of the homebrew above. Licences are in `Licences/`.

MacSaturn is free under the GPL, version 3 or later. Sega Saturn is a trademark of Sega, which has nothing to do with this.

## Licensing

This project is publicly distributed under the GNU General Public License, version 3 or later.

James Randall, as copyright holder, retains the right to distribute and license his original code under alternative terms, including incorporation into proprietary commercial products published under the Playable Things brand.

Third-party components remain subject to their respective licences. This statement does not alter the rights granted to recipients under the GNU General Public License.
