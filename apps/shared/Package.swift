// swift-tools-version: 6.2

import PackageDescription

let package = Package(
    name: "HeadroomKit",
    platforms: [.macOS(.v15)],
    products: [
        .library(name: "HeadroomKit", targets: ["HeadroomKit"])
    ],
    dependencies: [
        .package(path: "../../core/swift")
    ],
    targets: [
        .target(
            name: "HeadroomKit",
            dependencies: [
                .product(name: "HeadroomCore", package: "swift")
            ]
        ),
        .testTarget(
            name: "HeadroomKitTests",
            dependencies: [
                "HeadroomKit",
                .product(name: "HeadroomCore", package: "swift"),
            ]
        ),
    ]
)
