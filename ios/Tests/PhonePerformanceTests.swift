import XCTest

@MainActor
final class PhonePerformanceTests: XCTestCase {
    private lazy var app = XCUIApplication(bundleIdentifier: ProcessInfo.processInfo.environment["NEXT_PHONE"]!)
    private let firstTitle = "Performance task 320 Qzx"

    func testInteractions() throws {
        continueAfterFailure = false
        app.launchEnvironment = ["NEXT_FAULT": "performance-seed"]
        app.launchArguments = ["-manualSync"]
        defer { app.terminate() }

        // Populate the disposable database before timing fresh process launches.
        app.launch()
        see(app.buttons[firstTitle])
        app.terminate()
        app.launchEnvironment = ["NEXT_FAULT": "performance"]

        for sample in 1...3 {
            time("launch", sample) {
                app.launch()
                see(app.buttons[firstTitle])
            }
            see(app.buttons["tab-Search"]).tap()
            let search = see(app.textViews["Search tasks"])
            see(app.keyboards.firstMatch)
            search.tap()
            time("search", sample) {
                app.typeText("qzx")
                see(app.buttons["hit-Task-performance-task-320"])
            }
            XCTAssertEqual(search.value as? String, "qzx")

            see(app.buttons["tab-Next"]).tap()
            see(app.buttons["create"]).tap()
            let title = see(app.textViews["Title"])
            see(app.keyboards.firstMatch)
            title.tap()
            let saved = "Perf saved \(sample)"
            time("typing", sample) {
                app.typeText(saved)
                see(app.staticTexts["Draft saved"])
            }
            XCTAssertEqual(title.value as? String, saved)
            let save = see(app.buttons["Save"])
            time("save", sample) {
                save.tap()
                see(app.buttons[saved])
            }
            if sample < 3 { app.terminate() }
        }

        let lower = app.coordinate(withNormalizedOffset: CGVector(dx: 0.52, dy: 0.78))
        let upper = app.coordinate(withNormalizedOffset: CGVector(dx: 0.52, dy: 0.29))
        for sample in 1...5 {
            time("drag", sample) {
                lower.press(forDuration: 0.1, thenDragTo: upper, withVelocity: .default, thenHoldForDuration: 0.2)
            }
        }
        XCTAssertFalse(app.buttons[firstTitle].exists)
        let height = app.frame.height
        let remaining = app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", "Performance task "))
        let chosen = try XCTUnwrap(remaining.allElementsBoundByIndex.first { element in
            element.isHittable && (height * 0.38 ... height * 0.68).contains(element.frame.midY)
        })
        let label = chosen.label
        let anchor = chosen.frame.midY
        chosen.tap()
        XCTAssertEqual(see(app.buttons["rename"]).label, label)
        see(app.buttons["Back"]).tap()
        XCTAssertEqual(see(app.buttons[label]).frame.midY, anchor, accuracy: 3)
        see(app.buttons["tab-Review"]).tap()
        see(app.buttons["tab-Next"]).tap()
        XCTAssertEqual(see(app.buttons[label]).frame.midY, anchor, accuracy: 3)
    }

    @discardableResult
    private func see(_ element: XCUIElement, file: StaticString = #filePath, line: UInt = #line) -> XCUIElement {
        XCTAssertTrue(element.waitForExistence(timeout: 8), "Missing \(element)", file: file, line: line)
        return element
    }

    private func time(_ step: String, _ sample: Int, _ action: () -> Void) {
        let start = ProcessInfo.processInfo.systemUptime
        action()
        let milliseconds = (ProcessInfo.processInfo.systemUptime - start) * 1000
        print("NEXT_PERF_UI \(step) \(sample) \(String(format: "%.1f", milliseconds)) ms")
    }
}
