// swift-tools-version:6.2
import PackageDescription

// Zero for Mac: Zero's web page in a native window (build.sh makes the app). Its rules, apart, are tested.
let package = Package(
    name: "ZeroMac",
    platforms: [.macOS(.v14)],
    targets: [
        .target(name: "ShellRules"),
        .executableTarget(name: "Zero", dependencies: ["ShellRules"]),
        .testTarget(name: "ShellRulesTests", dependencies: ["ShellRules"]),
    ],
    swiftLanguageModes: [.v5]
)
