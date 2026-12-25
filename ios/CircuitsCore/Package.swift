// swift-tools-version: 6.0
import PackageDescription

// The Rust core, as Swift sees it. scripts/build-core.sh writes the source and the framework.
let package = Package(
    name: "CircuitsCore",
    platforms: [.iOS(.v18)],
    products: [.library(name: "CircuitsCore", targets: ["CircuitsCore"])],
    targets: [
        .target(name: "CircuitsCore", dependencies: ["CircuitsCoreFFI"], swiftSettings: [.swiftLanguageMode(.v5)]),
        .binaryTarget(name: "CircuitsCoreFFI", path: "CircuitsCoreFFI.xcframework"),
    ]
)
