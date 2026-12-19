// swift-tools-version: 6.2

// The Rust core for Apple platforms. `scripts/build-core` generates the
// XCFramework and the Swift bindings this package wraps.

import PackageDescription

let package = Package(
    name: "AiSwapCore",
    platforms: [.macOS(.v15)],
    products: [
        .library(name: "AiSwapCore", targets: ["AiSwapCore"])
    ],
    targets: [
        .binaryTarget(
            name: "AiSwapCoreFFI",
            path: "Generated/AiSwapCoreFFI.xcframework"
        ),
        .target(
            name: "AiSwapCore",
            dependencies: ["AiSwapCoreFFI"],
            path: "Generated/Sources/AiSwapCore"
        ),
    ]
)
