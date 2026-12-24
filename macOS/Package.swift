// swift-tools-version: 6.0
import PackageDescription

let package = Package(
    name: "DroidNest",
    platforms: [
        .macOS(.v14)
    ],
    products: [
        .library(name: "DroidNestCore", targets: ["DroidNestCore"]),
        .executable(name: "DroidNest", targets: ["DroidNest"])
    ],
    targets: [
        .target(
            name: "DroidNestCore",
            path: "Sources/DroidNestCore"
        ),
        .executableTarget(
            name: "DroidNest",
            dependencies: ["DroidNestCore"],
            path: "Sources/DroidNest"
        ),
        .testTarget(
            name: "DroidNestCoreTests",
            dependencies: ["DroidNestCore"],
            path: "Tests/DroidNestCoreTests"
        )
    ]
)
