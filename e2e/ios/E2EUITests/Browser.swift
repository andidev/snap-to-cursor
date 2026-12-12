import XCTest

/// The browser the phone page runs in, picked by `E2E_BROWSER` (`chrome`, the default, or `safari`).
struct Browser {
    enum Kind: String {
        case chrome, safari
    }

    let kind: Kind
    let app: XCUIApplication

    static func fromEnvironment() -> Browser {
        let raw = ProcessInfo.processInfo.environment["E2E_BROWSER"] ?? "chrome"
        let kind = Kind(rawValue: raw.lowercased()) ?? .chrome
        return Browser(kind: kind)
    }

    init(kind: Kind) {
        self.kind = kind
        switch kind {
        case .chrome: app = XCUIApplication(bundleIdentifier: "com.google.chrome.ios")
        case .safari: app = XCUIApplication(bundleIdentifier: "com.apple.mobilesafari")
        }
    }

    /// Opens `url` (plain `http://`) in this browser. XCUITest's activity log records the URL
    /// (pairing secret included) either way; the orchestrator redacts its output and deletes the xcresult.
    func open(_ url: String) {
        precondition(url.hasPrefix("http://"), "pairing URL must be http://")
        switch kind {
        case .chrome:
            // Chrome's own scheme: "googlechrome://host:port/#p=…".
            XCUIDevice.shared.system.open(URL(string: "googlechrome" + url.dropFirst("http".count))!)
        case .safari:
            // Safari has no http scheme of its own, the default browser may be another app,
            // XCUIApplication.open relaunches Safari and then never sees its accessibility load,
            // and the runner can't write the pasteboard from the background. So type the URL.
            // XCUITest logs it as it logs Chrome's opened URL; the orchestrator redacts both.
            typeIntoSafari(url)
        }
        // A system "Open in …?" sheet can appear the first time; accept it if it does.
        let springboard = XCUIApplication(bundleIdentifier: "com.apple.springboard")
        let openButton = springboard.buttons["Open"]
        if openButton.waitForExistence(timeout: 2) {
            openButton.tap()
        }
        _ = app.wait(for: .runningForeground, timeout: 15)
    }

    /// Leave any state a failed run may have left behind (Safari's find-on-page bar and its keyboard).
    func tidy() {
        let findDone = app.buttons["find.doneButton"]
        if findDone.exists { findDone.tap() }
    }

    private func typeIntoSafari(_ url: String) {
        app.activate()
        _ = app.wait(for: .runningForeground, timeout: 15)
        tidy()
        let bar = app.textFields["TabBarItemTitle"]
        if bar.waitForExistence(timeout: 10) { bar.tap() }
        let field = app.textFields["URL"]
        XCTAssertTrue(field.waitForExistence(timeout: 10), "Safari address field did not appear")
        let clear = app.buttons["Clear text"]
        if clear.waitForExistence(timeout: 2) { clear.tap() }
        field.typeText(url + "\n")
    }

    /// Any element on the page (or in the browser) whose label contains `text`.
    func element(containing text: String) -> XCUIElement {
        app.descendants(matching: .any).matching(NSPredicate(format: "label CONTAINS %@", text)).firstMatch
    }

    /// The page's connection badge text, e.g. "Connected".
    func badge(_ text: String) -> XCUIElement {
        app.staticTexts.matching(NSPredicate(format: "label == %@", text)).firstMatch
    }
}
