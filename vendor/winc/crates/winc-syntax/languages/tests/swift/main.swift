import Foundation
#if DEBUG
let level = 1
#endif
struct Point { var x: Double }
let s = "value \(Point(x: 1.0).x)"
let raw = #"no \(interpolation)"#
@MainActor func run() { if #available(iOS 16, *) { print(s) } }
