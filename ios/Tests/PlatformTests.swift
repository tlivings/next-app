import XCTest

@MainActor
final class PlatformTests: XCTestCase {
    func testPermissionAndTap() throws {
        continueAfterFailure = false
        let run = try XCTUnwrap(ProcessInfo.processInfo.environment["NEXT_TEST_RUN"])
        let springboard = XCUIApplication(bundleIdentifier: "com.apple.springboard")
        for choice in ["allow", "deny"] {
            let bundle = "org.next.enginecheck.\(choice).r\(run)"
            let app = XCUIApplication(bundleIdentifier: bundle)
            app.launchEnvironment = ["NEXT_PHASE": choice, "NEXT_RUN": run]
            app.launch()
            let alert = springboard.alerts.firstMatch
            XCTAssertTrue(alert.waitForExistence(timeout: 10))
            let button = choice == "allow" ? alert.buttons["Allow"] : alert.buttons.matching(
                NSPredicate(format: "label BEGINSWITH 'Don'")).firstMatch
            button.tap()
            XCTAssertTrue(app.wait(for: .runningForeground, timeout: 10))
            sleep(2)
            if choice == "deny" {
                checkSettings(app, bundle: bundle, run: run)
            }
            app.terminate()
            if choice == "allow" {
                let banner = springboard.staticTexts["Task reminder"]
                XCTAssertTrue(banner.waitForExistence(timeout: 15))
                banner.tap()
                XCTAssertTrue(app.wait(for: .runningForeground, timeout: 10))
                sleep(2)
                app.terminate()
            }
        }
    }

    private func checkSettings(_ app: XCUIApplication, bundle: String, run: String) {
        let settings = XCUIApplication(bundleIdentifier: "com.apple.Preferences")
        settings.terminate()
        app.launchEnvironment["NEXT_PHASE"] = "settings"
        app.launch()
        XCTAssertTrue(settings.wait(for: .runningForeground, timeout: 10))
        let title = settings.navigationBars["Trial " + run.suffix(6)]
        if !title.waitForExistence(timeout: 2) {
            select(settings.buttons["Apps"], in: settings)
            sleep(2)
            select(settings.buttons[bundle], in: settings)
        }
        XCTAssertTrue(title.waitForExistence(timeout: 5))
        let notifications = settings.buttons.matching(NSPredicate(format: "label BEGINSWITH 'Notifications'")).firstMatch
        XCTAssertTrue(notifications.waitForExistence(timeout: 5))
        notifications.tap()
        let toggle = settings.switches["Allow Notifications"].firstMatch
        for value in ["1", "0"] {
            if value == "0" { settings.activate() }
            XCTAssertTrue(toggle.waitForExistence(timeout: 5))
            toggle.coordinate(withNormalizedOffset: CGVector(dx: 0.9, dy: 0.5)).tap()
            sleep(1)
            XCTAssertEqual(toggle.value as? String, value)
            app.activate()
            XCTAssertTrue(app.wait(for: .runningForeground, timeout: 10))
            sleep(1)
        }
    }

    private func select(_ row: XCUIElement, in settings: XCUIApplication) {
        for _ in 0..<10 {
            if row.exists && row.isHittable { break }
            settings.swipeUp(velocity: .slow)
            sleep(1)
        }
        row.tap()
    }
}
