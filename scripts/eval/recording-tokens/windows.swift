// Prints the on-screen windows of one process as JSON lines: id, bounds (points, top-left
// origin), layer and title. Used by record_fixtures.py to find the fixture window.
// usage: swift windows.swift PID
import CoreGraphics
import Foundation

guard CommandLine.arguments.count == 2, let pid = Int(CommandLine.arguments[1]) else {
    FileHandle.standardError.write("usage: swift windows.swift PID\n".data(using: .utf8)!)
    exit(2)
}
let list = CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as? [[String: Any]] ?? []
for w in list where (w[kCGWindowOwnerPID as String] as? Int) == pid {
    let b = w[kCGWindowBounds as String] as? [String: Double] ?? [:]
    let out: [String: Any] = [
        "id": w[kCGWindowNumber as String] as? Int ?? 0,
        "layer": w[kCGWindowLayer as String] as? Int ?? 0,
        "title": w[kCGWindowName as String] as? String ?? "",
        "x": b["X"] ?? 0, "y": b["Y"] ?? 0, "w": b["Width"] ?? 0, "h": b["Height"] ?? 0,
    ]
    let data = try! JSONSerialization.data(withJSONObject: out)
    print(String(data: data, encoding: .utf8)!)
}
