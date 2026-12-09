// Input and alert helper for prompt-focus-check.sh. macOS only.
//
//   alert <seconds>          a harmless alert from UserNotificationCenter, the process that
//                            shows permission prompts; it closes by itself (no button pressed)
//   hotkey <keycode>         ⌘⇧ + key, posted system-wide (for the global shortcuts)
//   pidkey <pid> <keycode>   a key sent to that process only
//   drag <x1> <y1> <x2> <y2> a left-button drag, in global points
//   activate <pid>           brings that app forward
import AppKit
import CoreGraphics
import Foundation

let args = CommandLine.arguments
let source = CGEventSource(stateID: .hidSystemState)

func key(_ code: Int, _ flags: CGEventFlags, pid: pid_t? = nil) {
  for down in [true, false] {
    let e = CGEvent(keyboardEventSource: source, virtualKey: CGKeyCode(code), keyDown: down)!
    e.flags = flags
    if let pid { e.postToPid(pid) } else { e.post(tap: .cghidEventTap) }
    usleep(30_000)
  }
}

func mouse(_ type: CGEventType, _ x: Double, _ y: Double) {
  CGEvent(
    mouseEventSource: source, mouseType: type, mouseCursorPosition: CGPoint(x: x, y: y),
    mouseButton: .left)!.post(tap: .cghidEventTap)
}

func arg(_ i: Int) -> String {
  guard i < args.count else {
    FileHandle.standardError.write("prompt-focus-check: missing argument\n".data(using: .utf8)!)
    exit(2)
  }
  return args[i]
}

switch args.count > 1 ? args[1] : "" {
case "alert":
  var flags: CFOptionFlags = 0
  CFUserNotificationDisplayAlert(
    Double(arg(2)) ?? 2, 0, nil, nil, nil, "SnapToCursor focus check" as CFString,
    "Closes by itself in a moment." as CFString, "OK" as CFString, nil, nil, &flags)
case "hotkey":
  key(Int(arg(2))!, [.maskCommand, .maskShift])
case "pidkey":
  key(Int(arg(3))!, [], pid: pid_t(arg(2))!)
case "drag":
  let (x1, y1, x2, y2) = (Double(arg(2))!, Double(arg(3))!, Double(arg(4))!, Double(arg(5))!)
  mouse(.mouseMoved, x1, y1)
  usleep(100_000)
  mouse(.leftMouseDown, x1, y1)
  usleep(80_000)
  for i in 1...15 {
    let t = Double(i) / 15
    mouse(.leftMouseDragged, x1 + (x2 - x1) * t, y1 + (y2 - y1) * t)
    usleep(20_000)
  }
  mouse(.leftMouseUp, x2, y2)
case "activate":
  _ = NSRunningApplication(processIdentifier: pid_t(arg(2))!)?.activate(options: [])
default:
  FileHandle.standardError.write("prompt-focus-check: unknown command\n".data(using: .utf8)!)
  exit(2)
}
