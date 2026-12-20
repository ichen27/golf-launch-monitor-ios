// swift-tools-version: 5.9
import PackageDescription

#if os(Linux)
  let support = ["Accelerate", "JavaScriptCore", "simd"]
#else
  let support: [String] = []
#endif
let package = Package(
  name: "Horizontal",
  platforms: [.macOS(.v13)],
  targets: support.map { Target.target(name: $0) } + [
    .executableTarget(name: "SwingScope", dependencies: support.map { .byName(name: $0) }),
    .testTarget(name: "HorizontalTests", dependencies: ["SwingScope"]),
  ]
)
