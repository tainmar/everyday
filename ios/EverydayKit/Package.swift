// swift-tools-version: 6.0
import PackageDescription

// Platform-free logic shared by the iOS app. Kept free of UIKit/SwiftUI on purpose so it builds and
// tests on Linux CI as well as in Xcode.
let package = Package(
    name: "EverydayKit",
    platforms: [.iOS(.v17), .macOS(.v14)],
    products: [
        .library(name: "EverydayKit", targets: ["EverydayKit"]),
    ],
    targets: [
        .target(name: "EverydayKit"),
        .testTarget(name: "EverydayKitTests", dependencies: ["EverydayKit"]),
    ]
)
