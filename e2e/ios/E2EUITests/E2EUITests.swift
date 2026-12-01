import XCTest

/// Each test is one scenario step on the phone; `e2e/mac/orchestrator.mjs` drives the Mac side
/// (MCP calls, debug hooks) around it. Markers printed as `E2E-MARK <what>` reach the
/// orchestrator through xcodebuild's output.
final class E2EUITests: XCTestCase {
    var browser: Browser!
    private var currentStep = "setup"
    private let env = ProcessInfo.processInfo.environment

    static let notPaired = "This phone isn't paired"

    override func setUp() {
        continueAfterFailure = false
        Quiescence.skip()
        browser = Browser.fromEnvironment()
        XCUIDevice.shared.orientation = .portrait
    }

    /// On any failure: name the step, attach a screenshot and the browser's element tree.
    override func record(_ issue: XCTIssue) {
        var issue = issue
        issue.compactDescription = "step \(currentStep): \(issue.compactDescription)"
        let shot = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        shot.name = "failure-\(name)-\(currentStep)"
        shot.lifetime = .keepAlways
        issue.add(shot)
        let tree = XCTAttachment(string: browser?.app.debugDescription ?? "")
        tree.name = "tree-\(currentStep)"
        tree.lifetime = .keepAlways
        issue.add(tree)
        print("E2E-FAIL step=\(currentStep)")
        super.record(issue)
    }

    private func step(_ name: String, _ body: () throws -> Void) rethrows {
        currentStep = name
        print("E2E-STEP \(name)")
        try XCTContext.runActivity(named: "step: \(name)") { _ in try body() }
    }

    private func mark(_ what: String) {
        print("E2E-MARK \(what)")
    }

    private var pairingURL: String {
        env["PAIRING_URL"] ?? ""
    }

    private func waitFor(_ el: XCUIElement, _ what: String, timeout: TimeInterval) {
        XCTAssertTrue(el.waitForExistence(timeout: timeout), "\(what) did not appear within \(Int(timeout)) s")
    }

    private func waitConnected(timeout: TimeInterval = 30) {
        waitFor(browser.badge("Connected"), "badge Connected", timeout: timeout)
    }

    /// Bring the phone page to the front: reuse it if it already shows, else open the pairing URL.
    private func ensurePage() {
        step("open page") {
            browser.app.activate()
            _ = browser.app.wait(for: .runningForeground, timeout: 15)
            browser.tidy()
            if !browser.element(containing: "SnapToCursor").waitForExistence(timeout: 3) {
                XCTAssertFalse(pairingURL.isEmpty, "PAIRING_URL is not set")
                browser.open(pairingURL)
            }
            waitConnected()
        }
    }

    /// Tap the card's capture button and drive the native camera through to "Use …".
    /// The page starts sending as soon as the camera returns: there is no Send button.
    private func pick(video: Bool) {
        step(video ? "tap Record video" : "tap Take photo") {
            let button = browser.element(containing: video ? "Record video" : "Take photo")
            waitFor(button, "capture button", timeout: 20)
            button.tap()
        }
        let app = browser.app
        step("camera opens") {
            let shutter = video ? Camera.videoShutter(app) : Camera.photoShutter(app)
            waitFor(shutter, "camera shutter", timeout: 20)
            sleep(2)  // let the camera settle (focus, exposure)
            shutter.tap()
            if video {
                sleep(3)
                let stop = Camera.videoShutter(app)
                waitFor(stop, "stop button", timeout: 5)
                stop.tap()
            }
        }
        step(video ? "Use Video" : "Use Photo") {
            let use = Camera.useButton(app, video: video)
            waitFor(use, "Use button", timeout: 30)
            use.tap()
        }
    }

    /// Take a photo or video for the card; it is sent with no further tap.
    private func capture(video: Bool) {
        pick(video: video)
        step("no Send button") {
            XCTAssertFalse(browser.app.webViews.buttons["Send"].exists, "the page still shows a Send button")
        }
        step("Sent to the agent") {
            waitFor(browser.element(containing: "Sent to the agent"), "Sent confirmation", timeout: 120)
        }
    }

    func testSmoke() {
        step("launch") {
            browser.app.activate()
            XCTAssertTrue(browser.app.wait(for: .runningForeground, timeout: 20), "browser not in foreground")
        }
        mark("smoke-ok")
    }

    /// Scenario 1 (and the re-pair in 6): open the pairing URL, badge says Connected.
    func testPair() {
        step("open pairing URL") {
            XCTAssertFalse(pairingURL.isEmpty, "PAIRING_URL is not set")
            browser.open(pairingURL)
        }
        step("badge Connected") { waitConnected() }
        mark("connected")
        // Hold the page in front while the orchestrator checks the Mac's status.
        sleep(UInt32(env["E2E_HOLD_SECS"].flatMap(UInt32.init) ?? 8))
    }

    /// Scenario 2: the orchestrator's request_photo card; take and send a photo.
    func testPhoto() {
        ensurePage()
        step("card shows prompt") {
            waitFor(browser.element(containing: env["E2E_PROMPT"] ?? "?"), "request card", timeout: 30)
        }
        capture(video: false)
        mark("photo-sent")
    }

    /// Scenario 3: decline the card with a reason.
    func testDecline() {
        ensurePage()
        step("card shows prompt") {
            waitFor(browser.element(containing: env["E2E_PROMPT"] ?? "?"), "request card", timeout: 30)
        }
        decline()
        mark("declined")
    }

    /// Type the reason from E2E_REASON and tap Decline.
    private func decline() {
        step("type reason") {
            let field = browser.app.webViews.textFields.firstMatch  // not the address bar
            waitFor(field, "reason field", timeout: 10)
            field.tap()
            field.typeText(env["E2E_REASON"] ?? "no reason")
        }
        step("tap Decline") {
            let button = browser.app.webViews.buttons["Decline"]
            waitFor(button, "Decline button", timeout: 10)
            button.tap()
        }
        step("Declined") {
            waitFor(browser.app.staticTexts["Declined"], "Declined confirmation", timeout: 20)
        }
    }

    /// Scenario: take a photo, tap Cancel while it uploads; the card is back at its start, the
    /// orchestrator checks the request is still pending, and then the card is declined.
    func testCancel() {
        ensurePage()
        step("card shows prompt") {
            waitFor(browser.element(containing: env["E2E_PROMPT"] ?? "?"), "request card", timeout: 30)
        }
        pick(video: false)
        step("tap Cancel") {
            let cancel = browser.app.webViews.buttons["Cancel"]  // not the camera's Cancel
            waitFor(cancel, "Cancel button", timeout: 10)
            cancel.tap()
        }
        step("card back at start") {
            waitFor(browser.element(containing: "Take photo"), "Take photo button", timeout: 10)
            XCTAssertFalse(browser.element(containing: "Sent to the agent").exists, "the photo was sent")
            XCTAssertFalse(browser.element(containing: "Sending…").exists, "still sending")
        }
        mark("cancelled")
        sleep(UInt32(env["E2E_HOLD_SECS"].flatMap(UInt32.init) ?? 3))  // the orchestrator checks pending
        decline()
        mark("declined")
    }

    /// Scenario 4: record a ~3 s video for the card and send it.
    func testVideo() {
        ensurePage()
        step("card shows prompt") {
            waitFor(browser.element(containing: env["E2E_PROMPT"] ?? "?"), "request card", timeout: 30)
        }
        capture(video: true)
        mark("video-sent")
    }

    /// Scenario 5: the orchestrator pauses the Mac's SSE writes after `connected`; the badge
    /// must go Reconnecting… and then back to Connected.
    func testLiveness() {
        ensurePage()
        mark("connected")
        let start = Date()
        step("badge Reconnecting…") {
            waitFor(browser.badge("Reconnecting…"), "badge Reconnecting…", timeout: 45)
        }
        mark(String(format: "reconnecting-after %.1f", Date().timeIntervalSince(start)))
        step("badge Connected again") { waitConnected(timeout: 90) }
        mark(String(format: "connected-after %.1f", Date().timeIntervalSince(start)))
    }

    /// Scenario 6: the orchestrator revokes after `connected`; the not-paired message must show.
    func testUnpair() {
        ensurePage()
        mark("connected")
        step("not-paired message") {
            waitFor(browser.element(containing: Self.notPaired), "not-paired message", timeout: 30)
        }
        mark(String(format: "unpaired-at %.0f", Date().timeIntervalSince1970 * 1000))
        step("badge Not paired") {
            waitFor(browser.badge("Not paired"), "badge Not paired", timeout: 5)
        }
    }
}

/// The native camera presented for `<input capture>` (UIImagePickerController in the browser's process).
enum Camera {
    static func photoShutter(_ app: XCUIApplication) -> XCUIElement {
        app.buttons.matching(NSPredicate(format: "identifier == 'PhotoCapture' OR label == 'Take Picture'")).firstMatch
    }

    static func videoShutter(_ app: XCUIApplication) -> XCUIElement {
        app.buttons.matching(NSPredicate(format: "identifier == 'VideoCapture' OR label IN {'Record Video', 'Stop Recording', 'Take Video'}")).firstMatch
    }

    static func useButton(_ app: XCUIApplication, video: Bool) -> XCUIElement {
        let label = video ? "Use Video" : "Use Photo"
        return app.buttons.matching(NSPredicate(format: "label == %@ OR identifier == 'Done'", label)).firstMatch
    }
}

/// XCUITest waits for the app to go idle before every action (up to 60 s). A page with an open
/// EventSource never goes idle in the browser, so turn that wait into a no-op (runner process only).
enum Quiescence {
    private static var done = false

    static func skip() {
        guard !done, let cls = NSClassFromString("XCUIApplicationProcess") else { return }
        done = true
        let one: @convention(block) (AnyObject, Bool) -> Void = { _, _ in }
        let two: @convention(block) (AnyObject, Bool, Bool) -> Void = { _, _, _ in }
        if let m = class_getInstanceMethod(cls, NSSelectorFromString("waitForQuiescenceIncludingAnimationsIdle:")) {
            method_setImplementation(m, imp_implementationWithBlock(one))
        }
        if let m = class_getInstanceMethod(cls, NSSelectorFromString("waitForQuiescenceIncludingAnimationsIdle:isPreEvent:")) {
            method_setImplementation(m, imp_implementationWithBlock(two))
        }
    }
}
