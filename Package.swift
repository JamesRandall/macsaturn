// swift-tools-version: 6.2
import PackageDescription

// The core is Rust: scripts/build-core.sh makes build/lib/libsaturn.a first
// (scripts/build-app.sh does everything).
let package = Package(
    name: "MacSaturn",
    platforms: [.macOS(.v26)],
    products: [
        .executable(name: "macsaturn-mcp", targets: ["macsaturn-mcp"]),
        .executable(name: "MacSaturn", targets: ["MacSaturn"]),
    ],
    dependencies: [
        .package(url: "https://github.com/sparkle-project/Sparkle", from: "2.6.0"),
    ],
    targets: [
        .systemLibrary(name: "CSaturn", path: "ffi/include"),
        .target(name: "SaturnKit", dependencies: ["CSaturn"], path: "Apps/SaturnKit",
                linkerSettings: [.unsafeFlags(["-L\(Context.packageDirectory)/build/lib"])]),
        .target(name: "SaturnAgent", dependencies: ["SaturnKit"], path: "Tools/SaturnAgent"),
        .executableTarget(name: "macsaturn-mcp", dependencies: ["SaturnAgent"], path: "Tools/macsaturn-mcp"),
        .executableTarget(
            name: "MacSaturn",
            dependencies: ["SaturnKit", "SaturnAgent", .product(name: "Sparkle", package: "Sparkle")],
            path: "Apps/MacSaturn",
            exclude: ["Info.plist", "Resources"],
            // Sparkle.framework is embedded in Contents/Frameworks.
            linkerSettings: [.unsafeFlags(["-Xlinker", "-rpath", "-Xlinker", "@executable_path/../Frameworks"])]
        ),
        .testTarget(name: "SaturnAgentTests", dependencies: ["SaturnAgent"], path: "Tests/SaturnAgentTests"),
    ],
    swiftLanguageModes: [.v5]
)
