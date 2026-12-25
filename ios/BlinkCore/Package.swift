// swift-tools-version: 6.0
import PackageDescription

// The Rust core, as Swift sees it. scripts/build-core.sh writes the source and the framework.
let package = Package(
    name: "BlinkCore",
    platforms: [.iOS(.v18)],
    products: [.library(name: "BlinkCore", targets: ["BlinkCore"])],
    targets: [
        .target(name: "BlinkCore", dependencies: ["BlinkCoreFFI"], swiftSettings: [.swiftLanguageMode(.v5)]),
        .binaryTarget(name: "BlinkCoreFFI", path: "BlinkCoreFFI.xcframework"),
    ]
)
