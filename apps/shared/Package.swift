// swift-tools-version: 6.2

import PackageDescription

let package = Package(
    name: "AiSwapKit",
    platforms: [.macOS(.v15)],
    products: [
        .library(name: "AiSwapKit", targets: ["AiSwapKit"])
    ],
    dependencies: [
        .package(path: "../../core/swift")
    ],
    targets: [
        .target(
            name: "AiSwapKit",
            dependencies: [
                .product(name: "AiSwapCore", package: "swift")
            ]
        ),
        .testTarget(
            name: "AiSwapKitTests",
            dependencies: [
                "AiSwapKit",
                .product(name: "AiSwapCore", package: "swift"),
            ]
        ),
    ]
)
