// swift-tools-version: 6.2

// The Rust core for Apple platforms. `scripts/build-core` generates the
// XCFramework and the Swift bindings this package wraps.

import PackageDescription

let package = Package(
    name: "HeadroomCore",
    platforms: [.macOS(.v15)],
    products: [
        .library(name: "HeadroomCore", targets: ["HeadroomCore"])
    ],
    targets: [
        .binaryTarget(
            name: "HeadroomCoreFFI",
            path: "Generated/HeadroomCoreFFI.xcframework"
        ),
        .target(
            name: "HeadroomCore",
            dependencies: ["HeadroomCoreFFI"],
            path: "Generated/Sources/HeadroomCore"
        ),
    ]
)
