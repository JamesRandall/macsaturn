// swift-tools-version: 6.2
import PackageDescription

// The core is Rust: scripts/build-core.sh makes build/lib/libsaturn.a first
// (scripts/build-app.sh does everything on a Mac, and
// scripts/install-linux.sh on Linux).
//
// It builds on macOS (SwiftUI, AppKit and Metal) and on Linux (GTK 4 and
// libadwaita, with OpenGL, SDL and GStreamer). The manifest is evaluated on
// the machine that builds, so `#if os(Linux)` picks which. docs/linux.md says
// how the code divides.

#if os(Linux)
/// The parts of the app that only the Mac has.
let macOnly = ["Info.plist", "Resources", "Audio", "Rendering", "UI",
               "Debugger/DebuggerWindow.swift", "Debugger/VideoView.swift", "Debugger/ChipsWindow.swift",
               "Library/GameLibraryView.swift",
               "Services/Input.swift", "Services/Platform.swift", "Services/SelfTest.swift", "Services/Updates.swift", "Services/VideoRecorder.swift"]
let kitDependencies: [Target.Dependency] = ["CSaturn", "CZlib"]
let app = Target.executableTarget(
    name: "MacSaturn", dependencies: ["SaturnKit", "SaturnAgent", "CGtk", "CSDL3", "CGStreamer"],
    path: "Apps/MacSaturn", exclude: macOnly)
/// The system's libraries, through pkg-config (scripts/linux-deps.sh installs them).
let system: [Target] = [
    .systemLibrary(name: "CGtk", path: "Apps/System/CGtk", pkgConfig: "libadwaita-1 gtk4 epoxy"),
    .systemLibrary(name: "CSDL3", path: "Apps/System/CSDL3", pkgConfig: "sdl3"),
    .systemLibrary(name: "CGStreamer", path: "Apps/System/CGStreamer", pkgConfig: "gstreamer-1.0 gstreamer-app-1.0"),
    .systemLibrary(name: "CZlib", path: "Apps/System/CZlib", pkgConfig: "zlib"),
]
#else
let kitDependencies: [Target.Dependency] = ["CSaturn"]
let app = Target.executableTarget(
    name: "MacSaturn",
    dependencies: ["SaturnKit", "SaturnAgent", .product(name: "Sparkle", package: "Sparkle")],
    path: "Apps/MacSaturn",
    exclude: ["Info.plist", "Resources", "Linux"],
    // Sparkle.framework is embedded in Contents/Frameworks.
    linkerSettings: [.unsafeFlags(["-Xlinker", "-rpath", "-Xlinker", "@executable_path/../Frameworks"])]
)
let system: [Target] = []
#endif

let package = Package(
    name: "MacSaturn",
    platforms: [.macOS(.v26)],
    products: [
        .executable(name: "macsaturn-mcp", targets: ["macsaturn-mcp"]),
        .executable(name: "MacSaturn", targets: ["MacSaturn"]),
    ],
    dependencies: [
        // (Resolved on Linux too, so that Package.resolved is the same on both, but not built there.)
        .package(url: "https://github.com/sparkle-project/Sparkle", from: "2.6.0"),
    ],
    targets: [
        .systemLibrary(name: "CSaturn", path: "ffi/include"),
        .target(name: "SaturnKit", dependencies: kitDependencies, path: "Apps/SaturnKit",
                linkerSettings: [.unsafeFlags(["-L\(Context.packageDirectory)/build/lib"])]),
        .target(name: "SaturnAgent", dependencies: ["SaturnKit"], path: "Tools/SaturnAgent"),
        .executableTarget(name: "macsaturn-mcp", dependencies: ["SaturnAgent"], path: "Tools/macsaturn-mcp"),
        app,
        .testTarget(name: "SaturnAgentTests", dependencies: ["SaturnAgent"], path: "Tests/SaturnAgentTests"),
    ] + system,
    swiftLanguageModes: [.v5]
)
