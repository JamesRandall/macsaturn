# MacSaturn: Saturn debugger

Debug Saturn programs from VS Code, running in [MacSaturn](../../README.md)'s window.

Open a source file and press F5: MacSaturn assembles it, and its lines, labels and registers are there in the editor. For something built with GCC, build it with `-g` and use a configuration like this in `launch.json`:

```json
{ "type": "macsaturn", "request": "launch", "name": "Run", "program": "${workspaceFolder}/build/game.elf" }
```

To debug a disc, make `program` the disc image and `symbols` the ELF its program came from. `"request": "attach"` joins whatever's running in the window.

There are breakpoints on lines, functions, instructions and data, with conditions, counts and log messages; stepping back and running backwards, over the last minute; both processors’ registers (which you can change), memory and disassembly. Log messages are in the Debug Console.

To install it from here: `npx @vscode/vsce package` in this folder, then *Install from VSIX…* in VS Code.
