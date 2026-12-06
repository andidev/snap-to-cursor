// Synthetic input for the perf scenarios (scripts/perf/mac-baseline.sh).
//   mac-input key <keycode> [cmd,shift,alt,ctrl]   key press with exactly these modifiers
//   mac-input drag x1 y1 x2 y2                     left-button drag in global points
//   mac-input move x y
//   mac-input displays                             id x y w h per display
//   mac-input windows <pid>                        on-screen windows of pid: id x y w h layer
import AppKit
import CoreGraphics
import Foundation

let a = CommandLine.arguments
func post(_ e: CGEvent?) { e?.post(tap: .cghidEventTap); usleep(12_000) }
func flags(_ s: String) -> CGEventFlags {
  var f: CGEventFlags = []
  for p in s.split(separator: ",") {
    switch p {
    case "cmd": f.insert(.maskCommand)
    case "shift": f.insert(.maskShift)
    case "alt": f.insert(.maskAlternate)
    case "ctrl": f.insert(.maskControl)
    default: break
    }
  }
  return f
}
let src = CGEventSource(stateID: .hidSystemState)
switch a.count > 1 ? a[1] : "" {
case "key":
  let code = CGKeyCode(a[2])!
  let f = a.count > 3 ? flags(a[3]) : []
  for down in [true, false] {
    let e = CGEvent(keyboardEventSource: src, virtualKey: code, keyDown: down)
    e?.flags = f  // always set, so letters never inherit a stuck modifier
    post(e)
  }
case "activate":
  // A window SnapToCursor opens doesn't always make it the front app; keys must not reach
  // whatever is in front instead.
  guard let app = NSRunningApplication(processIdentifier: pid_t(a[2])!) else { exit(1) }
  app.activate(options: [.activateAllWindows])
  usleep(400_000)
case "click":
  let p = CGPoint(x: Double(a[2])!, y: Double(a[3])!)
  post(CGEvent(mouseEventSource: src, mouseType: .mouseMoved, mouseCursorPosition: p, mouseButton: .left))
  post(CGEvent(mouseEventSource: src, mouseType: .leftMouseDown, mouseCursorPosition: p, mouseButton: .left))
  post(CGEvent(mouseEventSource: src, mouseType: .leftMouseUp, mouseCursorPosition: p, mouseButton: .left))
case "move":
  post(CGEvent(mouseEventSource: src, mouseType: .mouseMoved,
               mouseCursorPosition: CGPoint(x: Double(a[2])!, y: Double(a[3])!), mouseButton: .left))
case "drag":
  let p1 = CGPoint(x: Double(a[2])!, y: Double(a[3])!), p2 = CGPoint(x: Double(a[4])!, y: Double(a[5])!)
  post(CGEvent(mouseEventSource: src, mouseType: .mouseMoved, mouseCursorPosition: p1, mouseButton: .left))
  post(CGEvent(mouseEventSource: src, mouseType: .leftMouseDown, mouseCursorPosition: p1, mouseButton: .left))
  for i in 1...20 {
    let t = Double(i) / 20
    post(CGEvent(mouseEventSource: src, mouseType: .leftMouseDragged,
                 mouseCursorPosition: CGPoint(x: p1.x + (p2.x - p1.x) * t, y: p1.y + (p2.y - p1.y) * t),
                 mouseButton: .left))
  }
  post(CGEvent(mouseEventSource: src, mouseType: .leftMouseUp, mouseCursorPosition: p2, mouseButton: .left))
case "displays":
  var ids = [CGDirectDisplayID](repeating: 0, count: 16); var n: UInt32 = 0
  CGGetActiveDisplayList(16, &ids, &n)
  for id in ids.prefix(Int(n)) {
    let b = CGDisplayBounds(id)
    print(id, Int(b.minX), Int(b.minY), Int(b.width), Int(b.height), CGDisplayPixelsWide(id))
  }
case "windows":
  let pid = Int(a[2])!
  let list = CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as! [[String: Any]]
  for w in list where (w[kCGWindowOwnerPID as String] as? Int) == pid {
    let b = w[kCGWindowBounds as String] as! [String: Double]
    print(w[kCGWindowNumber as String]!, Int(b["X"]!), Int(b["Y"]!), Int(b["Width"]!), Int(b["Height"]!),
          w[kCGWindowLayer as String]!)
  }
default:
  FileHandle.standardError.write("bad command\n".data(using: .utf8)!); exit(2)
}
