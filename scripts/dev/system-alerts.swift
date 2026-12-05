// Prints the text and buttons of system alerts on screen (permission prompts, TCC dialogs,
// app alerts), so a test run can see what macOS is asking without a screenshot. Read-only:
// it never clicks or types anything. Run it through scripts/dev/system-alerts.sh.
//
// An alert is an on-screen window above the normal level (layer > 0) from any process but
// the menu bar, Dock and similar always-there owners, any window of a process known to
// show alerts (UserNotificationCenter, CoreServicesUIAgent, SecurityAgent, ...), or a
// normal-level window that Accessibility calls a dialog. Only that window is read, never
// the app's other windows.
// Its text comes from the Accessibility API, so the process running this needs
// Accessibility; without it, only the owner and size are printed. Password fields are
// never read.
import ApplicationServices
import CoreGraphics
import Foundation

let alertOwners: Set<String> = [
    "UserNotificationCenter", "CoreServicesUIAgent", "SecurityAgent", "universalAccessAuthWarn",
    "coreautha", "loginwindow",
]
let ignoredOwners: Set<String> = [
    "Window Server", "Dock", "Control Center", "SystemUIServer", "Spotlight",
    "TextInputMenuAgent", "TextInputSwitcher", "Wallpaper", "WindowManager",
]

struct Alert {
    let number: Int
    let pid: pid_t
    let owner: String
    let title: String
    let frame: CGRect
}

func onScreenAlerts() -> [Alert] {
    guard let list = CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements], kCGNullWindowID) as? [[String: Any]] else {
        return []
    }
    return list.compactMap { w in
        let owner = w[kCGWindowOwnerName as String] as? String ?? "?"
        let layer = w[kCGWindowLayer as String] as? Int ?? 0
        guard !ignoredOwners.contains(owner), layer >= 0 else { return nil }
        let pid = w[kCGWindowOwnerPID as String] as? pid_t ?? 0
        var frame = CGRect.zero
        if let b = w[kCGWindowBounds as String] as? NSDictionary {
            CGRectMakeWithDictionaryRepresentation(b as CFDictionary, &frame)
        }
        let alert = Alert(number: w[kCGWindowNumber as String] as? Int ?? 0, pid: pid, owner: owner, title: w[kCGWindowName as String] as? String ?? "", frame: frame)
        if layer > 0 || alertOwners.contains(owner) { return alert }
        // A normal-level window counts only when Accessibility calls it a dialog
        // (display alert, NSAlert, a save sheet's window), never a regular app window.
        guard let ax = axWindow(for: alert) else { return nil }
        let subrole = attr(ax, kAXSubroleAttribute) as? String ?? ""
        return [kAXDialogSubrole, kAXSystemDialogSubrole].contains(subrole) ? alert : nil
    }
}

func attr(_ el: AXUIElement, _ name: String) -> AnyObject? {
    var v: AnyObject?
    return AXUIElementCopyAttributeValue(el, name as CFString, &v) == .success ? v : nil
}

func lines(of el: AXUIElement, depth: Int = 0, into out: inout [String]) {
    guard depth < 12 else { return }
    let role = attr(el, kAXRoleAttribute) as? String ?? ""
    let title = attr(el, kAXTitleAttribute) as? String ?? ""
    let value = attr(el, kAXValueAttribute)
    let desc = attr(el, kAXDescriptionAttribute) as? String ?? ""
    switch role {
    case kAXStaticTextRole:
        if let s = value as? String, !s.isEmpty { out.append("text: \(s)") }
    case kAXButtonRole:
        let label = title.isEmpty ? desc : title
        if !label.isEmpty { out.append("button: \(label)") }
    case kAXCheckBoxRole, kAXRadioButtonRole:
        let on = (value as? NSNumber)?.boolValue == true ? "on" : "off"
        out.append("\(role == kAXCheckBoxRole ? "checkbox" : "radio"): \(title.isEmpty ? desc : title) [\(on)]")
    case kAXTextFieldRole, kAXTextAreaRole:
        // AXSecureTextField (passwords) has its own role and is never read.
        if let s = value as? String, !s.isEmpty { out.append("field: \(s)") }
    default:
        break
    }
    for child in attr(el, kAXChildrenAttribute) as? [AXUIElement] ?? [] {
        lines(of: child, depth: depth + 1, into: &out)
    }
}

/// The app's AX window inside the on-screen window's bounds, so only the alert itself is
/// read, never the app's other windows. The on-screen bounds include the window shadow,
/// so the AX frame sits inside them rather than matching exactly.
func axWindow(for a: Alert) -> AXUIElement? {
    let app = AXUIElementCreateApplication(a.pid)
    let outer = a.frame.insetBy(dx: -2, dy: -2)
    var best: (AXUIElement, CGFloat)?
    for window in attr(app, kAXWindowsAttribute) as? [AXUIElement] ?? [] {
        var pos = CGPoint.zero, size = CGSize.zero
        if let p = attr(window, kAXPositionAttribute) { AXValueGetValue(p as! AXValue, .cgPoint, &pos) }
        if let z = attr(window, kAXSizeAttribute) { AXValueGetValue(z as! AXValue, .cgSize, &size) }
        let inner = CGRect(origin: pos, size: size)
        let area = inner.width * inner.height
        guard outer.contains(inner), area >= 0.25 * a.frame.width * a.frame.height else { continue }
        if best == nil || area > best!.1 { best = (window, area) }
    }
    return best?.0
}

func describe(_ alerts: [Alert]) -> String {
    var out: [String] = []
    for a in alerts {
        out.append("● \(a.owner) (pid \(a.pid))\(a.title.isEmpty ? "" : " “\(a.title)”") \(Int(a.frame.width))×\(Int(a.frame.height))")
        guard AXIsProcessTrusted() else {
            out.append("  (no Accessibility for this process: text can't be read)")
            continue
        }
        guard let window = axWindow(for: a) else {
            out.append("  (its text isn't exposed to Accessibility)")
            continue
        }
        var ls: [String] = []
        lines(of: window, into: &ls)
        out += ls.map { "  \($0)" }
    }
    return out.joined(separator: "\n")
}

// Arguments: [--wait <seconds>] waits for an alert to appear, polling every 0.5 s.
var wait = 0.0
let args = CommandLine.arguments.dropFirst()
if let i = args.firstIndex(of: "--wait"), args.index(after: i) < args.endIndex {
    wait = Double(args[args.index(after: i)]) ?? 0
}

// With --wait, windows already on screen (floating palettes and the like) don't count:
// it waits for a new one, then gives it a moment to finish animating in.
func key(_ a: Alert) -> Int { a.number }
let deadline = Date().addingTimeInterval(wait)
var alerts = onScreenAlerts()
if wait > 0 {
    let before = Set(alerts.map(key))
    while Date() < deadline && onScreenAlerts().allSatisfy({ before.contains(key($0)) }) {
        Thread.sleep(forTimeInterval: 0.25)
    }
    Thread.sleep(forTimeInterval: 0.8)
    alerts = onScreenAlerts()
}
if alerts.isEmpty {
    print("No system alerts on screen.")
    exit(1)
}
print(describe(alerts))
