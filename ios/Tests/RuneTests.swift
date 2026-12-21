import XCTest

@MainActor
final class RuneTests: XCTestCase {
    func snapshot(_ name: String) {
        let attachment = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        attachment.name = name
        attachment.lifetime = .keepAlways
        add(attachment)
    }

    func testEmbedded() { exercise("embedded") }
    func testStandalone() { exercise("standalone") }

    func testListEndAndLandscapeInput() {
        continueAfterFailure = false
        XCUIDevice.shared.orientation = .portrait
        for host in ["embedded", "standalone"] {
            let app = XCUIApplication(bundleIdentifier: "org.next.runetrial." + host)
            app.launch()
            defer {
                XCUIDevice.shared.orientation = .portrait
                app.terminate()
            }
            XCTAssertTrue(app.buttons["Sample 001"].waitForExistence(timeout: 8))
            let end = app.buttons["Sample 200"]
            for _ in 0..<24 {
                if end.exists && end.frame.height >= 55 { break }
                app.swipeUp(velocity: .fast)
            }
            XCTAssertTrue(end.waitForExistence(timeout: 4))
            XCTAssertTrue(end.isHittable)
            snapshot(host + "-end")
            end.tap()
            let field = app.textViews["Title"]
            XCTAssertTrue(field.waitForExistence(timeout: 4))
            field.tap()
            let keyboard = app.keyboards.firstMatch
            XCTAssertTrue(keyboard.waitForExistence(timeout: 4))
            app.typeText("Last")
            rotate(app, to: .landscapeLeft)
            app.typeText(" row")
            snapshot(host + "-wide")
            XCTAssertGreaterThanOrEqual(field.frame.minY, 0)
            XCTAssertGreaterThanOrEqual(field.frame.height, 44)
            XCTAssertLessThanOrEqual(app.buttons["Save"].frame.maxY, keyboard.frame.minY)
            app.buttons["Save"].tap()
            rotate(app, to: .portrait)
            XCTAssertTrue(app.buttons["Last row"].waitForExistence(timeout: 4))
        }
    }

    private func rotate(_ app: XCUIApplication, to orientation: UIDeviceOrientation) {
        XCUIDevice.shared.orientation = orientation
        let size = NSPredicate { _, _ in
            (app.frame.width > app.frame.height) == orientation.isLandscape
        }
        let rotated = XCTNSPredicateExpectation(predicate: size, object: app)
        wait(for: [rotated], timeout: 5)
    }

    func testPinnedExample() {
        let app = XCUIApplication(bundleIdentifier: "org.next.runetrial.standalone")
        app.launchEnvironment = ["NEXT_RUNE_HELLO": "1"]
        app.launch()
        defer { app.terminate() }
        let toggle = app.descendants(matching: .any)["Lights"].firstMatch
        XCTAssertTrue(toggle.waitForExistence(timeout: 8))
        toggle.tap()
        XCTAssertTrue(app.staticTexts["Lights on"].waitForExistence(timeout: 4))
        XCTAssertTrue(app.staticTexts["Taps: 1"].exists)
        snapshot("hello")
    }

    private func exercise(_ host: String) {
        continueAfterFailure = false
        XCUIDevice.shared.orientation = .portrait
        let app = XCUIApplication(bundleIdentifier: "org.next.runetrial." + host)
        app.launch()
        defer {
            XCUIDevice.shared.orientation = .portrait
            app.terminate()
        }
        let first = app.buttons["Sample 001"]
        let found = first.waitForExistence(timeout: 8)
        snapshot(host + "-list")
        XCTAssertTrue(found)
        XCTAssertGreaterThanOrEqual(first.frame.height, 44)
        first.tap()
        let title = app.textViews["Title"]
        XCTAssertTrue(title.waitForExistence(timeout: 3))
        XCTAssertFalse(app.buttons["Sample 002"].exists)
        title.tap()
        let keyboard = app.keyboards.firstMatch
        XCTAssertTrue(keyboard.waitForExistence(timeout: 4))
        app.typeText("NativeX" + XCUIKeyboardKey.delete.rawValue)
        snapshot(host + "-keyboard")
        let save = app.buttons["Save"]
        XCTAssertLessThanOrEqual(save.frame.maxY, keyboard.frame.minY)
        save.tap()
        XCTAssertTrue(app.buttons["Native"].waitForExistence(timeout: 4))
        XCTAssertTrue(keyboard.waitForNonExistence(timeout: 4))
        app.buttons["Native"].tap()
        XCTAssertTrue(title.waitForExistence(timeout: 3))
        title.tap()
        app.typeText("discard")
        app.buttons["Cancel"].tap()
        XCTAssertTrue(app.buttons["Native"].waitForExistence(timeout: 4))
        XCTAssertTrue(keyboard.waitForNonExistence(timeout: 4))

        app.buttons["Sample 002"].tap()
        XCTAssertTrue(title.waitForExistence(timeout: 3))
        title.tap()
        app.typeText("Return\n")
        XCTAssertTrue(app.buttons["Return"].waitForExistence(timeout: 4))
        XCTAssertTrue(keyboard.waitForNonExistence(timeout: 4))
        let lower = app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.85))
        let upper = app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.22))
        for _ in 0..<3 {
            lower.press(forDuration: 0.1, thenDragTo: upper, withVelocity: .default, thenHoldForDuration: 0.3)
        }
        snapshot(host + "-scrolled")
        XCTAssertFalse(app.buttons["Return"].exists)
        XCTAssertFalse(app.buttons["Native"].exists)
        XCTAssertFalse(title.exists)
        let visible = app.buttons.allElementsBoundByIndex.first {
            $0.frame.midY > app.frame.height * 0.4 && $0.frame.midY < app.frame.height * 0.7
        }
        guard let visible else { return XCTFail("No rows after swipes") }
        let label = visible.label
        XCTAssertGreaterThan(label, "Sample 010")
        visible.tap()
        XCTAssertTrue(app.staticTexts[label].waitForExistence(timeout: 4))
        app.buttons["Cancel"].tap()
        XCTAssertTrue(app.buttons[label].waitForExistence(timeout: 4))
        XCUIDevice.shared.press(.home)
        XCTAssertTrue(app.wait(for: .runningBackground, timeout: 5) || app.state == .runningBackgroundSuspended)
        app.activate()
        XCTAssertTrue(app.buttons[label].isHittable)
        rotate(app, to: .landscapeLeft)
        snapshot(host + "-landscape")
        rotate(app, to: .portrait)
        for _ in 0..<6 {
            if app.buttons["Native"].exists { break }
            app.swipeDown(velocity: .fast)
        }
        XCTAssertTrue(app.buttons["Native"].isHittable)
        XCTAssertTrue(app.buttons["Return"].isHittable)
    }
}

@MainActor
final class RuneScalingTests: XCTestCase {
    func testLargeDarkEditor() {
        continueAfterFailure = false
        XCUIDevice.shared.orientation = .portrait
        for host in ["embedded", "standalone"] {
            let app = XCUIApplication(bundleIdentifier: "org.next.runetrial." + host)
            app.launch()
            defer { app.terminate() }
            let first = app.buttons["Sample 001"]
            XCTAssertTrue(first.waitForExistence(timeout: 8))
            XCTAssertGreaterThan(first.frame.height, 90)
            first.tap()
            let field = app.textViews["Title"]
            XCTAssertTrue(field.waitForExistence(timeout: 4))
            field.tap()
            let keyboard = app.keyboards.firstMatch
            XCTAssertTrue(keyboard.waitForExistence(timeout: 4))
            app.typeText("Large")
            let shot = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
            shot.name = host + "-large"
            shot.lifetime = .keepAlways
            add(shot)
            XCTAssertGreaterThan(field.frame.minY, 60)
            XCTAssertLessThanOrEqual(app.buttons["Save"].frame.maxY, keyboard.frame.minY)
            app.buttons["Save"].tap()
            XCTAssertTrue(app.buttons["Large"].waitForExistence(timeout: 4))
        }
    }
}
