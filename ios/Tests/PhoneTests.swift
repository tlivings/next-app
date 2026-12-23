import XCTest

@MainActor
final class PreviewDeviceTests: XCTestCase {
    func testStandaloneCaptureAfterRestart() throws {
        try XCTSkipIf(ProcessInfo.processInfo.environment["NEXT_DEVICE_PREVIEW"] != "1",
                      "Run only against an isolated Next Preview installation")
        continueAfterFailure = false
        let app = XCUIApplication()
        let title = "Preview check " + UUID().uuidString.prefix(8).lowercased()
        let note = "Saved from the physical iPhone."
        func tap(_ name: String, file: StaticString = #filePath, line: UInt = #line) {
            let button = app.buttons[name]
            XCTAssertTrue(button.waitForExistence(timeout: 8), name, file: file, line: line)
            button.tap()
        }

        app.launch()
        tap("create")
        XCTAssertTrue(app.keyboards.firstMatch.waitForExistence(timeout: 5))
        app.textViews["Title"].tap()
        app.typeText(title)
        tap("Save")
        tap(title)
        app.textViews["Message"].tap()
        app.typeText(note)
        tap("send-message")
        XCTAssertTrue(app.buttons[note].waitForExistence(timeout: 8))

        XCUIDevice.shared.press(.home)
        XCTAssertTrue(app.wait(for: .runningBackground, timeout: 8) ||
                      app.state == .runningBackgroundSuspended)
        app.activate()
        XCTAssertTrue(app.buttons[note].waitForExistence(timeout: 8))

        app.terminate()
        app.launch()
        tap("tab-Search")
        app.textViews["Search tasks"].tap()
        app.typeText(title)
        tap(title)
        XCTAssertTrue(app.buttons[note].waitForExistence(timeout: 8))
    }

    func testTimedReminderOpensCold() throws {
        try XCTSkipIf(ProcessInfo.processInfo.environment["NEXT_DEVICE_PREVIEW"] != "1",
                      "Run only against an isolated Next Preview installation")
        continueAfterFailure = false
        let app = XCUIApplication()
        let springboard = XCUIApplication(bundleIdentifier: "com.apple.springboard")
        let title = "Preview reminder " + UUID().uuidString.prefix(8).lowercased()
        func tap(_ name: String, file: StaticString = #filePath, line: UInt = #line) {
            let button = app.buttons[name]
            XCTAssertTrue(button.waitForExistence(timeout: 8), name, file: file, line: line)
            button.tap()
        }
        func openSettings() {
            tap("tab-All tasks")
            tap("view-settings")
            tap("App settings")
        }

        app.launch()
        openSettings()
        if app.buttons["Enable reminders"].exists {
            tap("Enable reminders")
            let allow = springboard.alerts.firstMatch.buttons["Allow"]
            XCTAssertTrue(allow.waitForExistence(timeout: 10))
            allow.tap()
        }
        XCTAssertTrue(app.staticTexts["0 scheduled"].waitForExistence(timeout: 8))
        tap("Done")
        tap("create")
        XCTAssertTrue(app.keyboards.firstMatch.waitForExistence(timeout: 5))
        app.textViews["Title"].tap()
        app.typeText(title)
        tap("Reminder")
        tap("Date and time")

        let wheels = app.datePickers.firstMatch.pickerWheels
        XCTAssertTrue(wheels.element(boundBy: 2).waitForExistence(timeout: 8))
        let due = Date().addingTimeInterval(120)
        let time = Calendar.current.dateComponents([.hour, .minute], from: due)
        let hour = try XCTUnwrap(time.hour)
        let minute = try XCTUnwrap(time.minute)
        let twelveHour = wheels.count == 4
        if twelveHour {
            wheels.element(boundBy: 3).adjust(toPickerWheelValue: hour < 12 ? "AM" : "PM")
        }
        let shownHour = twelveHour ? (hour + 11) % 12 + 1 : hour
        wheels.element(boundBy: 1).adjust(toPickerWheelValue: String(shownHour))
        wheels.element(boundBy: 2).adjust(toPickerWheelValue: String(format: "%02d", minute))
        if !Calendar.current.isDateInToday(due) {
            tap("Tomorrow")
        }
        tap("Set reminder")
        tap("Save")
        openSettings()
        XCTAssertTrue(app.staticTexts["1 scheduled"].waitForExistence(timeout: 8))
        app.terminate()
        let banner = springboard.staticTexts["Task reminder"]
        XCTAssertTrue(banner.waitForExistence(timeout: 125))
        banner.tap()
        XCTAssertTrue(app.wait(for: .runningForeground, timeout: 8))
        XCTAssertTrue(app.buttons["rename"].waitForExistence(timeout: 8))
        XCTAssertEqual(app.buttons["rename"].label, title)
        tap("More")
        tap("Acknowledge reminder")
    }
}

@MainActor
final class ReminderTests: XCTestCase {
    func testColdOpen() {
        continueAfterFailure = false
        let app = XCUIApplication(bundleIdentifier: ProcessInfo.processInfo.environment["NEXT_PHONE"]!)
        app.launchArguments = ["-nearReminder"]
        app.launch()
        defer { app.terminate() }
        func tap(_ name:String) {
            let button = app.buttons[name]
            XCTAssertTrue(button.exists || button.waitForExistence(timeout:6),name)
            button.tap()
        }
        func openSettings() {
            tap("tab-All tasks")
            tap("view-settings")
            tap("App settings")
        }
        openSettings()
        tap("Enable reminders")
        let springboard = XCUIApplication(bundleIdentifier:"com.apple.springboard")
        let allow = springboard.alerts.firstMatch.buttons["Allow"]
        XCTAssertTrue(allow.waitForExistence(timeout:10))
        allow.tap()
        XCTAssertTrue(app.staticTexts["0 scheduled"].waitForExistence(timeout:6))
        tap("Done")
        tap("create")
        XCTAssertTrue(app.keyboards.firstMatch.waitForExistence(timeout: 5))
        app.textViews["Title"].tap()
        app.typeText("Cold launch")
        tap("Reminder")
        XCTAssertTrue(app.keyboards.firstMatch.waitForNonExistence(timeout:4))
        tap("Date and time")
        tap("Set reminder")
        tap("Save")
        openSettings()
        XCTAssertTrue(app.staticTexts["1 scheduled"].waitForExistence(timeout:6))
        app.terminate()
        let banner = springboard.staticTexts["Task reminder"]
        XCTAssertTrue(banner.waitForExistence(timeout:100))
        banner.tap()
        XCTAssertTrue(app.wait(for:.runningForeground,timeout:8))
        XCTAssertTrue(app.buttons["rename"].waitForExistence(timeout:8))
        XCTAssertEqual(app.buttons["rename"].label,"Cold launch")
        tap("More")
        tap("Acknowledge reminder")
        tap("Back")
        openSettings()
        XCTAssertTrue(app.staticTexts["0 scheduled"].waitForExistence(timeout:5))
    }
}

@MainActor
final class ServicesTests: XCTestCase {
    private lazy var app = XCUIApplication(bundleIdentifier: ProcessInfo.processInfo.environment["NEXT_PHONE"]!)

    private func shot(_ name: String) {
        let attachment = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        attachment.name = name
        attachment.lifetime = .keepAlways
        add(attachment)
    }

    private func see(_ element: XCUIElement, file: StaticString = #filePath, line: UInt = #line) {
        if !element.exists && !element.waitForExistence(timeout: 8) {
            shot("missing")
            print(app.debugDescription.prefix(1800))
            XCTFail("Missing \(element)", file: file, line: line)
        }
    }

    private func openNotes() {
        tap("tab-All tasks")
        if !app.buttons["view-Notes"].exists { tap("tab-All tasks") }
        tap("view-Notes")
    }

    private func tap(_ key: String, file: StaticString = #filePath, line: UInt = #line) {
        see(app.buttons[key], file:file, line:line)
        app.buttons[key].tap()
    }

    private func checkSyncStatus(_ expected: String) {
        tap("view-settings")
        see(app.buttons[expected])
        tap("Done")
    }

    private func capture(_ title: String, restrictedTo project: String? = nil) {
        let choose = app.buttons["create"].label == "Choose where to add a task"
        tap("create")
        if choose { tap("all") }
        let field = app.textViews["Title"]
        see(field)
        XCTAssertTrue(app.keyboards.firstMatch.waitForExistence(timeout:4))
        if let project {
            XCTAssertEqual(app.buttons["destination"].label, project)
            tap("destination")
            XCTAssertTrue(app.keyboards.firstMatch.waitForNonExistence(timeout: 5))
            see(app.buttons[project])
            XCTAssertFalse(app.buttons["Unfiled"].exists)
            XCTAssertFalse(app.staticTexts["Areas"].exists)
            tap("Back")
            see(field)
            field.tap()
            XCTAssertTrue(app.keyboards.firstMatch.waitForExistence(timeout: 4))
        }
        app.typeText(title)
        tap("Save")
        XCTAssertTrue(app.textViews["Title"].waitForNonExistence(timeout: 6))
    }

    func testPairedAutomationSettings() {
        continueAfterFailure = false
        app.launchArguments = ["-manualSync"]
        app.launch()
        defer { app.terminate() }
        tap("view-settings")
        tap("status")
        tap("Scan pairing code")
        see(app.buttons["Sync now"])
        tap("Sync now")
        checkSyncStatus("Synced")
        tap("view-settings")
        tap("App settings")
        if ProcessInfo.processInfo.environment["NEXT_OUTCOME"] == "project" {
            see(app.staticTexts.containing(NSPredicate(format: "label BEGINSWITH %@", "Task automation applies to the whole library")).firstMatch)
            XCTAssertFalse(app.buttons["Task automation"].exists)
            XCTAssertFalse(app.buttons["Agent completions"].exists)
            return
        }
        checkAlertPreferences()
        if !app.buttons["Task automation"].isHittable { app.swipeUp() }
        tap("Task automation")
        tap("Remove from Next")
        let preview = app.buttons["Preview changes"]
        for _ in 0..<4 where !preview.isHittable { app.swipeUp() }
        tap("Preview changes")
        tap("Apply library policies")
        see(app.buttons["Task automation"])
        if !app.buttons["Sync"].isHittable { app.swipeUp() }
        tap("Sync")
        tap("Sync now")
        see(app.staticTexts["Synced"])
    }

    func testProject() {
        continueAfterFailure = false
        app.launchArguments = ["-manualSync"]
        app.launch()
        defer { app.terminate() }
        tap("view-settings")
        tap("status")
        tap("Scan pairing code")
        see(app.buttons["Sync now"])
        app.terminate()
        app.launch()
        see(app.buttons["Sync now"])
        tap("Sync now")
        checkSyncStatus("Synced")
        tap("view-settings")
        tap("Choose focus")
        see(app.buttons["kitchen"])
        XCTAssertFalse(app.buttons["other"].exists)
        XCTAssertFalse(app.buttons["New project"].exists)
        tap("Back")
        tap("Done")
        capture("Kitchen order", restrictedTo: "kitchen")
        tap("tab-All tasks")
        tap("view-All")
        see(app.buttons["Kitchen order"])
        tap("view-settings")
        tap("status")
        see(app.staticTexts["Shared project"])
        tap("Sync now")
        see(app.staticTexts["Cannot reach the authority. Changes stay on this phone."])
        see(app.staticTexts["Out of date"])
        see(app.staticTexts["1 pending · 0 denied · 0 conflicts · 0 uncertain"])
        shot("offline")
        tap("Retry sync")
        see(app.staticTexts["Synced"])
        tap("Done")
        tap("Kitchen order")
        tap("Back")
        tap("view-settings")
        tap("status")
        tap("Sync now")
        see(app.staticTexts["Access revoked. This iPhone is using its own library."])
        tap("Done")
        tap("tab-All tasks")
        tap("view-All")
        XCTAssertFalse(app.buttons["Kitchen order"].exists)
    }

    private func checkAlertPreferences() {
        see(app.buttons["Agent completions"])
        see(app.buttons["Timed reminders"])
        tap("Mentions")
        let handle = app.alerts.firstMatch.textFields.firstMatch
        see(handle)
        handle.tap()
        handle.typeText("alex")
        app.alerts.firstMatch.buttons["Save"].tap()
        see(app.buttons["My mention handle"])
        XCTAssertEqual(app.buttons["My mention handle"].label, "My mention handle, @alex")
        XCTAssertEqual(app.buttons["Mentions"].label, "Mentions, On")
        tap("Agent completions")
        tap("Timed reminders")
        XCTAssertEqual(app.buttons["Agent completions"].label, "Agent completions, On")
        XCTAssertEqual(app.buttons["Timed reminders"].label, "Timed reminders, On")
        shot("replica")
    }

    private func openPrivateTask() {
        tap("Private")
        let landed = NSPredicate { _, _ in
            let back = self.app.buttons["Back"]
            return back.exists && back.frame.minX < 25 && back.isHittable
        }
        let ready = XCTNSPredicateExpectation(predicate: landed, object: app)
        XCTAssertEqual(XCTWaiter.wait(for: [ready], timeout: 4), .completed)
        if app.buttons["detail-fields"].value as? String == "collapsed" { tap("detail-fields") }
    }

    func testConnectedProduct() {
        continueAfterFailure = false
        app.launchArguments = ["-manualSync"]
        app.launch()
        defer { app.terminate() }
        tap("view-settings")
        tap("status")
        tap("Scan pairing code")
        see(app.buttons["Sync now"])
        shot("claim")
        tap("Sync now")
        checkSyncStatus("Synced")
        for (i, tab) in ["tab-Next","tab-All tasks","view-Notes","tab-Search"].enumerated() {
            if tab == "view-Notes" { openNotes() } else { tap(tab) }
            capture("Pull \(i)")
            checkSyncStatus("Out of date")
            let start = app.coordinate(withNormalizedOffset: CGVector(dx:0.47,dy:0.35))
            start.press(forDuration:0.1, thenDragTo:start.withOffset(CGVector(dx:0,dy:165)))
            checkSyncStatus("Synced")
            shot("synced-\(i)")
        }
        app.terminate()
        app.launch()
        checkSyncStatus("Synced")
        tap("tab-All tasks")
        tap("view-All")
        tap("Pull 0")
        tap("Edit")
        XCTAssertTrue(app.keyboards.firstMatch.waitForExistence(timeout:4))
        app.typeText(" local")
        tap("Save")
        tap("Back")
        see(app.buttons["Pull 0 local"])
        openNotes()
        tap("view-settings")
        tap("Filter and sort")
        tap("Task notes")
        tap("Back")
        tap("Done")
        app.coordinate(withNormalizedOffset:CGVector(dx:0.5,dy:0.4)).press(forDuration:0.1,
            thenDragTo:app.coordinate(withNormalizedOffset:CGVector(dx:0.5,dy:0.65)))
        checkSyncStatus("Sync failed")
        tap("view-settings")
        tap("status")
        tap("Resolve · Pull 0 local")
        shot("conflict")
        tap("Keep authority title")
        see(app.staticTexts["Synced"])
        tap("Done")
        tap("tab-All tasks")
        if app.buttons["view-All"].exists { tap("view-All") }
        see(app.buttons["Remote title"])
        tap("view-settings")
        tap("App settings")
        checkAlertPreferences()
        if !app.buttons["Sync"].isHittable { app.swipeUp() }
        tap("Sync")
        tap("On this iPhone")
        checkSyncStatus("On iPhone")
        capture("Private")
        tap("tab-All tasks")
        tap("view-All")
        openPrivateTask()
        tap("schedule")
        tap("Date and time")
        tap("Set reminder")
        see(app.buttons["Back"])
        tap("Back")
        tap("view-settings")
        tap("App settings")
        tap("Enable reminders")
        let springboard = XCUIApplication(bundleIdentifier:"com.apple.springboard")
        let allow = springboard.alerts.firstMatch.buttons["Allow"]
        see(allow)
        allow.tap()
        see(app.staticTexts["1 scheduled"])
        tap("Timed reminders")
        see(app.staticTexts["0 scheduled"])
        tap("Timed reminders")
        see(app.staticTexts["1 scheduled"])
        shot("scheduled")
        app.terminate()
        app.launch()
        tap("tab-All tasks")
        tap("view-settings")
        tap("App settings")
        see(app.staticTexts["1 scheduled"])
        tap("Done")
        tap("tab-All tasks")
        tap("view-All")
        openPrivateTask()
        tap("schedule")
        tap("Day only")
        tap("Set reminder")
        tap("Back")
        tap("view-settings")
        tap("App settings")
        see(app.staticTexts["0 scheduled"])
        tap("Done")
        openPrivateTask()
        tap("assign")
        see(app.textViews["Name or handle"])
        app.textViews["Name or handle"].tap()
        app.typeText("Mara")
        tap("Assign")
        see(app.textViews["Message"])
        app.textViews["Message"].tap()
        app.typeText("Use blue ink\n")
        see(app.buttons["Use blue ink"])
        tap("More")
        XCTAssertTrue(app.keyboards.firstMatch.waitForNonExistence(timeout:4))
        shot("task-actions")
        tap("Convert to Note")
        tap("Confirm conversion")
        see(app.buttons["Undo conversion"])
        tap("view-settings")
        tap("Filter and sort")
        tap("Independent")
        tap("Title")
        tap("Back")
        tap("Done")
        tap("Private")
        tap("Open conversation")
        see(app.buttons["Use blue ink"])
        shot("independent")
        tap("More")
        tap("Copy as Markdown")
        tap("Back")
        tap("Undo conversion")
        tap("Private")
        see(app.buttons["Use blue ink"])
        tap("More")
        tap("Maybe later (clears reminder)")
        tap("Back")
        tap("Undo task change")
        tap("Private")
        tap("More")
        tap("Maybe later (clears reminder)")
        tap("Back")
        tap("Browse")
        shot("browse")
        tap("Maybe later")
        tap("Private")
        tap("More")
        tap("Return to active")
        tap("Back")
        tap("Back")
        tap("view-All")
        tap("Select")
        tap("Select Private")
        shot("selection")
        tap("Actions")
        shot("bulk")
        tap("Complete")
        tap("Undo")
        tap("Private")
        tap("More")
        tap("Drop task")
        tap("Browse")
        tap("Dropped")
        tap("Private")
        tap("More")
        tap("Restore task")
        tap("Back")
        tap("Back")
        tap("view-All")
        see(app.buttons["Private"])
        tap("Browse")
        tap("Activity")
        see(app.descendants(matching: .any)["activity-title"])
        shot("activity")
        tap("Cancel")
        tap("Done")
        tap("view-settings")
        tap("App settings")
        tap("Task automation")
        tap("Auto-delete dropped tasks")
        if !app.buttons["Preview changes"].isHittable { app.swipeUp() }
        tap("Preview changes")
        see(app.buttons["Apply library policies"])
        shot("preview")
        tap("Cancel")
        tap("Back")
        tap("Done")
        tap("Private")
        tap("More")
        tap("Delete task")
        see(app.buttons["Delete permanently"])
        tap("Cancel")
        see(app.buttons["Use blue ink"])
    }

    func testSyncOutcome() {
        continueAfterFailure = false
        let outcome = ProcessInfo.processInfo.environment["NEXT_OUTCOME"]!
        let title = "Outcome \(outcome)"
        let counts = outcome == "denied" ? "0 pending · 1 denied · 0 conflicts · 0 uncertain"
            : "0 pending · 0 denied · 0 conflicts · 1 uncertain"
        app.launchArguments = ["-manualSync"]
        app.launch()
        defer { app.terminate() }

        tap("view-settings")
        tap("status")
        tap("Scan pairing code")
        see(app.buttons["Sync now"])
        shot("outcome-claim")
        tap("Sync now")
        checkSyncStatus("Synced")
        capture(title)
        tap("tab-All tasks")
        tap("view-All")
        see(app.buttons[title])
        tap("view-settings")
        tap("status")
        see(app.staticTexts["1 pending · 0 denied · 0 conflicts · 0 uncertain"])
        tap("Sync now")
        if outcome == "uncertain" && !app.staticTexts[counts].waitForExistence(timeout: 8) {
            tap(app.buttons["Retry sync"].exists ? "Retry sync" : "Sync now")
        }
        see(app.staticTexts[counts])
        see(app.staticTexts["Sync failed"])
        shot("sync-\(outcome)")
        app.terminate()
        app.launch()
        tap("view-settings")
        tap("status")
        see(app.staticTexts[counts])
        see(app.staticTexts["Sync failed"])
        see(app.staticTexts["Shared library"])
        XCTAssertFalse(app.staticTexts["Synced"].exists)
        tap("Done")
        tap("tab-All tasks")
        tap("view-All")
        if outcome == "uncertain" {
            see(app.buttons[title])
        } else {
            XCTAssertFalse(app.buttons[title].exists)
        }
    }
}

@MainActor
final class PhoneTests: XCTestCase {
    private lazy var app = XCUIApplication(bundleIdentifier: ProcessInfo.processInfo.environment["NEXT_PHONE"]!)

    private func shot(_ name: String) {
        let attachment = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        attachment.name = name
        attachment.lifetime = .keepAlways
        add(attachment)
    }

    @discardableResult
    private func see(_ item: XCUIElement, file: StaticString = #filePath, line: UInt = #line) -> XCUIElement {
        if !item.exists && !item.waitForExistence(timeout: 5) {
            shot("missing")
            print(app.debugDescription.prefix(2300))
            XCTFail("Missing \(item)", file: file, line: line)
        }
        return item
    }

    private func openNotes() {
        tap("tab-All tasks")
        if !app.buttons["view-Notes"].exists { tap("tab-All tasks") }
        waitForLibraryDirectory()
        tapSettled("view-Notes")
    }

    private func tap(_ name: String, file: StaticString = #filePath, line: UInt = #line) {
        see(app.buttons[name], file: file, line: line).tap()
    }

    private func expandDetails() {
        waitForPush()
        tap("detail-fields")
        see(app.buttons["detail-project"])
    }

    // The accessibility tree can appear before a transition has finished.
    private func tapSettled(_ name: String, file: StaticString = #filePath, line: UInt = #line) {
        let button = see(app.buttons[name], file: file, line: line)
        var previous = CGRect.null
        let settled = NSPredicate { _, _ in
            let frame = button.frame
            defer { previous = frame }
            return button.isHittable && frame == previous
        }
        let ready = XCTNSPredicateExpectation(predicate: settled, object: button)
        XCTAssertEqual(XCTWaiter.wait(for: [ready], timeout: 5), .completed, file: file, line: line)
        button.tap()
    }

    private func openQuickEntry() {
        XCUIDevice.shared.press(.home)
        let springboard = XCUIApplication(bundleIdentifier: "com.apple.springboard")
        let bundle = ProcessInfo.processInfo.environment["NEXT_PHONE"]!
        let icons = springboard.icons.matching(identifier: "Next \(bundle.suffix(6))")
        let screen = springboard.frame
        var target: CGRect?
        for _ in 0..<6 {
            // SpringBoard can expose a second copy of the icon in App Library outside the screen.
            target = icons.allElementsBoundByIndex.map(\.frame).first {
                !$0.isEmpty && !$0.isInfinite && screen.contains($0)
            }
            if target != nil { break }
            springboard.swipeLeft()
        }
        guard let target else {
            XCTFail("Missing Home Screen icon for \(bundle)")
            return
        }
        springboard.coordinate(withNormalizedOffset: .zero)
            .withOffset(CGVector(dx: target.midX - screen.minX, dy: target.midY - screen.minY))
            .press(forDuration: 1.0)
        see(springboard.buttons["Quick Entry"].firstMatch).tap()
        XCTAssertTrue(app.wait(for: .runningForeground, timeout: 8))
        XCTAssertTrue(app.keyboards.firstMatch.waitForExistence(timeout: 5))
    }

    private func focusComposer() {
        waitForPush()
        see(app.textViews["Message"]).tap()
        XCTAssertTrue(app.keyboards.firstMatch.waitForExistence(timeout: 5))
    }

    private func appendToTitle(_ suffix: String) {
        // The editor opens at the end. Tapping again can move the insertion point.
        see(app.textViews["Title"])
        XCTAssertTrue(app.keyboards.firstMatch.waitForExistence(timeout: 5))
        app.typeText(suffix)
    }

    private func focusTitle() {
        let field = see(app.textViews["Title"])
        // The keyboard moves the sheet. Tap the field at its final position.
        XCTAssertTrue(app.keyboards.firstMatch.waitForExistence(timeout: 5))
        field.tap()
    }

    private func enter(_ value: String) {
        focusTitle()
        app.typeText(value)
        shot("input")
        tap("Save")
        XCTAssertTrue(app.textViews["Title"].waitForNonExistence(timeout: 5))
    }

    func testTaskAutomationSettings() {
        continueAfterFailure = false
        app.launchArguments = ["-policySettings"]
        app.launch()
        defer { app.terminate() }
        func openRules() {
            tap("view-settings")
            tap("App settings")
            tap("Task automation")
        }
        func visible(_ name: String) -> XCUIElement {
            let button = app.buttons[name]
            for _ in 0..<4 where !button.isHittable || !app.frame.contains(button.frame) { app.swipeUp() }
            return see(button)
        }
        openRules()
        see(app.buttons["Remove from Next"])
        see(app.buttons["Move to Maybe later"])
        XCTAssertFalse(visible("Auto-delete dropped tasks").isSelected)
        XCTAssertFalse(see(app.buttons["Auto-delete completed tasks"]).isSelected)
        tap("Auto-delete dropped tasks")
        tap("edit-days-Auto-delete dropped tasks")
        let days = see(app.descendants(matching: .any)["Auto-delete dropped tasks in days"])
        func enterDays(_ value: String) {
            days.coordinate(withNormalizedOffset: CGVector(dx: 0.9, dy: 0.5)).tap()
            let old = days.value as? String ?? ""
            app.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: old.count) + value + "\n")
        }
        enterDays("0")
        see(app.staticTexts["Enter a whole number of days greater than zero."])
        XCTAssertFalse(app.buttons["Preview changes"].isEnabled)
        enterDays("47")
        visible("Preview changes").tap()
        see(app.buttons["Apply library policies"])
        tap("Cancel")
        visible("Reset changes").tap()
        XCTAssertFalse(visible("Auto-delete dropped tasks").isSelected)
        tap("Auto-delete dropped tasks")
        tap("edit-days-Auto-delete dropped tasks")
        enterDays("47")
        visible("Preview changes").tap()
        tap("Apply library policies")
        see(app.buttons["Task automation"])
        app.terminate()
        app.launch()
        openRules()
        // Rune's sheet crossfade continues after XCTest sees the destination controls.
        RunLoop.current.run(until: Date(timeIntervalSinceNow: 0.5))
        shot("task-automation")
        XCTAssertTrue(visible("edit-days-Auto-delete dropped tasks").label.contains("47 days"))
    }

    func testTaskDetailLayout() {
        continueAfterFailure = false
        app.launchArguments = ["-taskDetail", "-next.appearance", "Dark"]
        app.launchEnvironment = ["NEXT_FAULT": "task-detail"]
        app.launch()
        defer { app.terminate() }
        let row = see(app.buttons["Pick up supplies"])
        XCTAssertLessThanOrEqual(see(app.buttons["Complete Pick up supplies"]).frame.maxX, row.frame.minX)
        XCTAssertFalse(app.staticTexts["Up next"].exists)
        shot("simplified-next-list")
        row.tap()
        XCTAssertFalse(app.buttons["detail-project"].exists)
        see(app.staticTexts["Winter’s Veil Shopping · Home"])
        let fields = see(app.buttons["detail-fields"])
        let onScreen = NSPredicate { _, _ in fields.isHittable && abs(fields.frame.midX - self.app.frame.midX) < 2 }
        XCTAssertEqual(XCTWaiter.wait(for: [XCTNSPredicateExpectation(predicate: onScreen, object: fields)], timeout: 4), .completed)
        shot("simplified-task-detail")
        let detailX = fields.frame.minX
        func checkHeading(_ label: String) {
            XCTAssertEqual(see(app.staticTexts[label]).frame.minX, detailX, accuracy: 1)
        }
        checkHeading("No notes yet")
        fields.tap()
        let project = see(app.buttons["detail-project"])
        let landed = NSPredicate { _, _ in
            let button = self.app.buttons["detail-project"]
            return button.frame.minX < 40 && button.isHittable
        }
        let ready = XCTNSPredicateExpectation(predicate: landed, object: project)
        XCTAssertEqual(XCTWaiter.wait(for: [ready], timeout: 4), .completed)
        XCTAssertEqual(project.label, "Project, Winter’s Veil Shopping")
        let area = see(app.staticTexts["Home · via project"])
        let assignee = see(app.buttons["assign"])
        XCTAssertFalse(app.buttons["detail-area"].exists)
        XCTAssertEqual(assignee.frame.minX, project.frame.minX, accuracy: 1)
        XCTAssertLessThan(project.frame.maxY, area.frame.minY)
        XCTAssertLessThan(area.frame.maxY, assignee.frame.minY)
        shot("task-detail-fields")
        checkHeading("No notes yet")
        for (message, heading) in [("Order the paper stars in ivory.", "1 note"), ("Two packs are on hold.", "2 notes")] {
            see(app.textViews["Message"]).tap()
            app.typeText(message)
            tap("send-message")
            checkHeading(heading)
            if heading == "1 note" {
                tap("Back")
                see(row).tap()
                let returned = XCTNSPredicateExpectation(predicate: onScreen, object: fields)
                XCTAssertEqual(XCTWaiter.wait(for: [returned], timeout: 4), .completed)
                XCTAssertFalse(project.exists)
                checkHeading(heading)
                shot("task-detail-one-note")
            }
        }
        shot("task-detail-note-count")
    }

    private func waitForPush() {
        let back = see(app.buttons["Back"])
        let landed = NSPredicate { _, _ in
            let button = self.app.buttons["Back"]
            return button.frame.minX < 25 && button.isHittable
        }
        let ready = XCTNSPredicateExpectation(predicate: landed, object: back)
        XCTAssertEqual(XCTWaiter.wait(for: [ready], timeout: 3), .completed)
    }

    private func waitForLibraryDirectory() {
        let heading = see(app.descendants(matching: .any)["page"])
        let directory = NSPredicate { _, _ in heading.label == "Library" && self.app.buttons["library-more"].exists }
        let ready = XCTNSPredicateExpectation(predicate: directory, object: heading)
        XCTAssertEqual(XCTWaiter.wait(for: [ready], timeout: 4), .completed)
    }

    func testListFeedback() {
        continueAfterFailure = false
        app.launchArguments = ["-manualSync", "-feedback"]
        app.launch()
        defer { app.terminate() }
        func pull(above content: XCUIElement) {
            let start = app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.80))
            let restingY = content.frame.minY
            start.press(forDuration: 0.1, thenDragTo: start.withOffset(CGVector(dx: 0, dy: 38)))
            XCTAssertFalse(app.staticTexts["Updated"].exists)
            start.press(forDuration: 0.1, thenDragTo: start.withOffset(CGVector(dx: 0, dy: 110)))
            let updated = see(app.staticTexts["Updated"])
            XCTAssertLessThanOrEqual(updated.frame.maxY, content.frame.minY)
            shot("pull-feedback")
            XCTAssertTrue(updated.waitForNonExistence(timeout: 4))
            let restored = XCTNSPredicateExpectation(predicate: NSPredicate { _, _ in
                abs(content.frame.minY - restingY) <= 1
            }, object: content)
            XCTAssertEqual(XCTWaiter.wait(for: [restored], timeout: 3), .completed)
        }
        see(app.buttons["create"])
        pull(above: app.descendants(matching: .any)["page"])
        tap("activity")
        see(app.buttons["Cancel"])
        pull(above: app.buttons["activity-Unseen"])
        tap("Cancel")
        for title in ["Dismiss change", "Expire change", "Reverse change"] {
            tap("create")
            enter(title)
            tap(title)
            waitForPush()
            if title == "Reverse change" {
                tap("detail-fields")
                tap("Remove from Next")
                tap("Make Next")
                see(app.buttons["Remove from Next"])
            }
            tap("More")
            let later = see(app.buttons["Maybe later"])
            let visible = NSPredicate { _, _ in
                let button = self.app.buttons["Maybe later"]
                return button.frame.maxY < self.app.frame.maxY && button.isHittable
            }
            let ready = XCTNSPredicateExpectation(predicate: visible, object: later)
            XCTAssertEqual(XCTWaiter.wait(for: [ready], timeout: 3), .completed)
            tap("Maybe later")
            tap("Back")
            let undo = see(app.buttons["Undo task change"])
            if title == "Dismiss change" {
                shot("dismiss-undo")
                tap("Dismiss undo")
                XCTAssertTrue(undo.waitForNonExistence(timeout: 1))
            } else if title == "Expire change" {
                XCTAssertTrue(undo.waitForNonExistence(timeout: 6))
            } else {
                undo.tap()
                see(app.buttons[title])
                tap("Complete " + title)
                see(app.buttons["Undo completion: " + title])
                tap("Undo completion: " + title)
                see(app.buttons["Complete " + title])
                tap("tab-All tasks")
                tap("view-All")
                see(app.buttons[title])
                waitForPush()
                tap("Back")
                see(app.buttons["view-All"])
                return
            }
            XCTAssertFalse(app.buttons[title].exists)
        }
    }

    func testSettingsAppearanceAndSyncNavigation() {
        continueAfterFailure = false
        app.launchArguments = ["-visual"]
        app.launch()
        defer { app.terminate() }
        func scrollToButton(_ name: String) {
            let button = app.buttons[name]
            for _ in 0..<3 where !button.isHittable {
                app.swipeUp()
            }
            tap(name)
        }
        see(app.buttons["create"])
        let tabs = ["tab-Next", "tab-Review", "tab-All tasks", "tab-Search"].map { see(app.buttons[$0]) }
        let positions = tabs.map { $0.frame.midX }
        for (left, right) in zip(tabs, tabs.dropFirst()) { XCTAssertLessThanOrEqual(left.frame.maxX, right.frame.minX) }
        tap("tab-Review")
        XCTAssertEqual(see(app.descendants(matching: .any)["page"]).label, "Review")
        XCTAssertFalse(see(app.buttons["create"]).isEnabled)
        for (tab, position) in zip(tabs, positions) {
            XCTAssertEqual(tab.frame.midX, position, accuracy: 1)
        }
        shot("review-stable-dock")
        tap("tab-Next")
        XCTAssertTrue(see(app.buttons["create"]).isEnabled)
        shot("next-initial")
        tap("create")
        focusTitle()
        let titleHeading = see(app.staticTexts["New task"])
        let restingY = titleHeading.frame.midY
        app.typeText("Check the print samples")
        let draftStatus = see(app.staticTexts["Draft saved"])
        let statusY = draftStatus.frame.midY
        XCTAssertEqual(titleHeading.frame.midY, restingY, accuracy: 1)
        app.typeText(" before approving the cover")
        XCTAssertEqual(see(app.staticTexts["Draft saved"]).frame.midY, statusY, accuracy: 1)
        XCTAssertEqual(titleHeading.frame.midY, restingY, accuracy: 1)
        XCTAssertGreaterThan(app.textViews["Title"].frame.height, 100)
        XCTAssertLessThanOrEqual(app.buttons["destination"].frame.maxY, app.buttons["when"].frame.minY)
        shot("roomier-new-task")
        tap("Save")
        see(app.buttons["Check the print samples before approving the cover"])
        shot("next-populated")
        tap("Check the print samples before approving the cover")
        XCTAssertFalse(app.buttons["Jump to newest"].exists)
        XCTAssertTrue(see(app.buttons["activity"]).isHittable)
        shot("task-title-layout")
        tap("Back")
        tap("tab-All tasks")
        XCTAssertEqual(see(app.descendants(matching: .any)["page"]).label, "Library")
        XCTAssertEqual(see(app.buttons["create"]).label, "Choose where to add a task")
        tap("create")
        let filingTitle = see(app.descendants(matching: .any)["filing-title"])
        let closeFiling = see(app.buttons["Cancel"])
        XCTAssertEqual(filingTitle.label, "File in")
        XCTAssertLessThanOrEqual(filingTitle.frame.maxX, closeFiling.frame.minX)
        XCTAssertFalse(app.textViews["Title"].exists)
        shot("library-capture-destination")
        tap("Cancel")
        tap("create")
        tap("Unfiled")
        XCTAssertEqual(see(app.buttons["destination"]).label, "Unfiled")
        tap("Cancel")
        XCTAssertTrue(app.textViews["Title"].waitForNonExistence(timeout: 5))
        tap("view-Reminders")
        tap("create")
        tap("Tomorrow")
        tap("Set reminder")
        enter("Tomorrow’s check-in")
        tap("tab-Next")
        XCTAssertFalse(app.buttons["Tomorrow’s check-in"].exists)
        tap("upcoming")
        XCTAssertTrue(see(app.buttons["Tomorrow’s check-in"]).isHittable)
        XCTAssertTrue(see(app.buttons["Check the print samples before approving the cover"]).exists)
        XCTAssertEqual(see(app.descendants(matching: .any)["page"]).label, "Next")
        XCTAssertFalse(app.buttons["Back"].exists)
        shot("next-reminders-expanded")
        tap("Tomorrow’s check-in")
        waitForPush()
        tap("Back")
        XCTAssertTrue(see(app.buttons["Tomorrow’s check-in"]).exists)
        tap("upcoming")
        XCTAssertFalse(app.buttons["Tomorrow’s check-in"].exists)
        XCTAssertEqual(see(app.descendants(matching: .any)["page"]).label, "Next")
        tap("tab-Search")
        XCTAssertTrue(see(app.buttons["activity"]).isHittable)
        let query = see(app.textViews["Search tasks"])
        query.tap()
        app.typeText("cover\n")
        let taskTitle = "Check the print samples before approving the cover"
        let complete = see(app.buttons["Complete " + taskTitle])
        let match = see(app.buttons[taskTitle])
        XCTAssertGreaterThanOrEqual(complete.frame.width, 44)
        XCTAssertLessThanOrEqual(complete.frame.maxX, match.frame.minX)
        shot("search-results")
        tap("Complete " + taskTitle)
        see(app.descendants(matching: .any)["Completed"].firstMatch)
        XCTAssertFalse(app.buttons["rename"].exists)
        tap("Undo completion: " + taskTitle)
        see(app.buttons["Complete " + taskTitle])
        tap(taskTitle)
        XCTAssertEqual(see(app.buttons["rename"]).label, taskTitle)
        tap("Back")
        XCTAssertEqual(query.value as? String, "cover")
        tap("Clear")
        XCTAssertFalse(app.buttons["Clear"].exists)
        tap("tab-All tasks")
        tap("tab-All tasks")
        XCTAssertFalse(app.buttons["view-MaybeLater"].exists)
        waitForLibraryDirectory()
        tap("view-Next")
        XCTAssertEqual(see(app.descendants(matching: .any)["page"]).label, "Next")
        tap("tab-All tasks")
        tap("view-Notes")
        XCTAssertEqual(see(app.descendants(matching: .any)["page"]).label, "Notes")
        tap("tab-All tasks")
        shot("library-landing")
        tap("new-project")
        let project = "My GTD App Project"
        enter(project)
        let heading = see(app.descendants(matching: .any)["page"])
        let notes = see(app.buttons["page"])
        XCTAssertEqual(heading.label, project)
        XCTAssertTrue(see(app.buttons["create"]).isHittable)
        XCTAssertFalse(app.buttons["project-notes"].exists)
        XCTAssertTrue(notes.isHittable)
        XCTAssertTrue(see(app.buttons["Project settings"]).isHittable)
        let projectActivity = see(app.buttons["activity"])
        XCTAssertTrue(projectActivity.isHittable)
        XCTAssertLessThanOrEqual(see(app.buttons["Back"]).frame.maxX, projectActivity.frame.minX)
        shot("project-header")
        tap("activity")
        XCTAssertTrue(see(app.buttons["activity-Unseen"]).isSelected)
        tap("Cancel")
        XCTAssertEqual(see(app.descendants(matching: .any)["page"]).label, project)
        tap("page")
        see(app.textViews["Message"])
        let projectFields = see(app.buttons["project-fields"])
        func checkProjectCount(_ label: String) {
            XCTAssertEqual(see(app.staticTexts[label]).frame.minX, projectFields.frame.minX, accuracy: 1)
        }
        waitForPush()
        checkProjectCount("No notes yet")
        shot("project-no-notes")
        XCTAssertFalse(app.buttons["Change project area"].exists)
        focusComposer()
        app.typeText("Scope approved")
        tap("send-message")
        see(app.buttons["Scope approved"])
        checkProjectCount("1 note")
        shot("project-chat")
        XCTAssertTrue(see(app.buttons["activity"]).isHittable)
        XCTAssertLessThan(see(app.buttons["Back"]).frame.midX, app.frame.width / 4)
        tap("Back")
        XCTAssertEqual(see(app.descendants(matching: .any)["page"]).label, project)
        tap("create")
        XCTAssertEqual(see(app.buttons["destination"]).label, project)
        tap("Cancel")
        XCTAssertTrue(app.textViews["Title"].waitForNonExistence(timeout: 5))
        tap("Back")
        tap("create")
        let unfiledRow = see(app.buttons["Unfiled"])
        let projectRow = see(app.buttons[project])
        XCTAssertEqual(unfiledRow.frame.minX, projectRow.frame.minX, accuracy: 1)
        XCTAssertEqual(unfiledRow.frame.maxX, projectRow.frame.maxX, accuracy: 1)
        XCTAssertLessThanOrEqual(unfiledRow.frame.maxY, projectRow.frame.minY)
        XCTAssertTrue(projectRow.isHittable)
        shot("library-filing-picker")
        tap(project)
        XCTAssertEqual(see(app.buttons["destination"]).label, project)
        tap("Cancel")
        XCTAssertTrue(app.textViews["Title"].waitForNonExistence(timeout: 5))
        tap(project)
        tap("view-settings")
        let viewSettingsTitle = see(app.descendants(matching: .any)["view-settings-title"])
        let closeViewSettings = see(app.buttons["Done"])
        XCTAssertLessThanOrEqual(viewSettingsTitle.frame.maxX, closeViewSettings.frame.minX)
        let settingsRows = ["Choose focus", "Filter and sort", "Project settings", "App settings"]
            .map { see(app.buttons[$0]) }
        for option in settingsRows {
            XCTAssertTrue(option.isHittable)
            XCTAssertEqual(option.frame.minX, settingsRows[0].frame.minX, accuracy: 1)
            XCTAssertEqual(option.frame.maxX, settingsRows[0].frame.maxX, accuracy: 1)
        }
        for (upper, lower) in zip(settingsRows, settingsRows.dropFirst()) {
            XCTAssertLessThanOrEqual(upper.frame.maxY, lower.frame.minY)
        }
        shot("project-view-settings")
        tap("Project settings")
        see(app.buttons["Change project area"])
        see(app.buttons["Default assignee"])
        see(app.buttons["Scope approved"])
        waitForPush()
        checkProjectCount("1 note")
        shot("project-inspector-expanded")
        tap("project-fields")
        XCTAssertTrue(app.buttons["Change project area"].waitForNonExistence(timeout: 4))
        focusComposer()
        app.typeText("Next steps agreed")
        tap("send-message")
        checkProjectCount("2 notes")
        shot("project-inspector-collapsed")
        tap("Back")
        tap("tab-All tasks")
        XCTAssertEqual(see(app.descendants(matching: .any)["page"]).label, "Library")
        see(app.buttons[project])
        waitForLibraryDirectory()
        tap("library-more")
        see(app.buttons["view-MaybeLater"])
        see(app.buttons["view-History"])
        see(app.buttons["view-Dropped"])
        shot("library-more-expanded")
        let moreFrame = see(app.buttons["library-more"]).frame
        let morePosition = app.coordinate(withNormalizedOffset: .zero)
            .withOffset(CGVector(dx: moreFrame.midX - app.frame.minX, dy: moreFrame.midY - app.frame.minY))
        tap("view-History")
        XCTAssertEqual(see(app.descendants(matching: .any)["page"]).label, "Completed")
        XCTAssertFalse(app.buttons["create"].exists)
        XCTAssertTrue(see(app.buttons["activity"]).isHittable)
        waitForPush()
        tap("Back")
        waitForLibraryDirectory()
        see(app.buttons["view-History"])
        // Back restores the directory's scroll position and the disclosure's touch target.
        morePosition.tap()
        XCTAssertTrue(app.buttons["view-MaybeLater"].waitForNonExistence(timeout: 3))
        tap("view-Reminders")
        XCTAssertEqual(see(app.descendants(matching: .any)["page"]).label, "Reminders")
        see(app.staticTexts["Today"])
        see(app.buttons["Tomorrow’s check-in"])
        waitForPush()
        shot("reminders-list")
        tap("Back")
        tap("activity")
        let unseenTab = see(app.buttons["activity-Unseen"])
        let allTab = see(app.buttons["activity-All activity"])
        XCTAssertLessThanOrEqual(unseenTab.frame.maxX, allTab.frame.minX)
        XCTAssertTrue(unseenTab.isSelected)
        see(app.staticTexts["You’re caught up"])
        XCTAssertFalse(app.buttons["Mark all as seen"].exists)
        shot("activity-unseen")
        let compactTop = unseenTab.frame.minY
        tap("activity-All activity")
        XCTAssertTrue(see(app.buttons["activity-All activity"]).isSelected)
        let expanded = XCTNSPredicateExpectation(predicate: NSPredicate { _, _ in
            allTab.frame.minY < compactTop - 20 && allTab.isHittable
        }, object: allTab)
        XCTAssertEqual(XCTWaiter.wait(for: [expanded], timeout: 3), .completed)
        shot("activity-expanded")
        XCTAssertLessThan(allTab.frame.minY, compactTop)
        tap("activity-Unseen")
        let contracted = XCTNSPredicateExpectation(predicate: NSPredicate { _, _ in
            abs(unseenTab.frame.minY - compactTop) <= 1 && unseenTab.isHittable
        }, object: unseenTab)
        XCTAssertEqual(XCTWaiter.wait(for: [contracted], timeout: 3), .completed)
        XCTAssertEqual(unseenTab.frame.minY, compactTop, accuracy: 1)
        tap("Cancel")
        tap("activity")
        XCTAssertTrue(see(app.buttons["activity-Unseen"]).isSelected)
        tap("Cancel")
        tap("view-settings")
        XCTAssertFalse(app.buttons["Project settings"].exists)
        XCTAssertFalse(app.buttons["Filter and sort"].exists)
        shot("library-view-settings")
        tap("App settings")
        XCTAssertEqual(see(app.buttons["Appearance"]).label, "Appearance, System")
        shot("settings-system")
        tap("Appearance")
        tap("Dark")
        tap("Back")
        XCTAssertEqual(see(app.buttons["Appearance"]).label, "Appearance, Dark")
        shot("settings-dark")
        scrollToButton("Sync")
        see(app.staticTexts["On iPhone"])
        see(app.buttons["Scan pairing code"])
        shot("sync-private")
        tap("Back")
        see(app.buttons["Appearance"])
        tap("Done")
        app.terminate()
        app.launch()
        tap("tab-All tasks")
        tap("view-settings")
        tap("App settings")
        XCTAssertEqual(see(app.buttons["Appearance"]).label, "Appearance, Dark")
        tap("Appearance")
        tap("Light")
        tap("Back")
        XCTAssertEqual(see(app.buttons["Appearance"]).label, "Appearance, Light")
        shot("settings-light")
        tap("Appearance")
        tap("System")
        tap("Back")
        XCTAssertEqual(see(app.buttons["Appearance"]).label, "Appearance, System")
        tap("Done")
        tap("view-settings")
        tap("status")
        see(app.staticTexts["On iPhone"])
        tap("Back")
        see(app.buttons["status"])
        tap("Done")
        see(app.buttons["view-settings"])
        let addProject = see(app.buttons["new-project"])
        XCTAssertEqual(addProject.label, "New project")
        XCTAssertGreaterThanOrEqual(addProject.frame.width, 44)
        addProject.tap()
        enter("Studio")
        tap("Back")
        waitForLibraryDirectory()
        tap("Reorder")
        see(app.buttons["Done"])
        let studio = see(app.buttons["Studio"])
        let other = see(app.buttons[project])
        let studioWasFirst = studio.frame.midY < other.frame.midY
        tap(studioWasFirst ? "Move Studio down" : "Move Studio up")
        let moved = NSPredicate { _, _ in (studio.frame.midY < other.frame.midY) != studioWasFirst }
        XCTAssertEqual(XCTWaiter.wait(for: [XCTNSPredicateExpectation(predicate: moved, object: nil)], timeout: 4), .completed)
        tap("Done")
        shot("library-project-icons")
    }

    func testHomeScreenQuickEntry() {
        continueAfterFailure = false
        // A SpringBoard cold launch uses the normal library without XCTest launch arguments.
        app.launch()
        defer { app.terminate() }
        openNotes()
        openQuickEntry()
        XCTAssertEqual(see(app.buttons["destination"]).label, "Unfiled")
        focusTitle()
        app.typeText("Draft through shortcut")
        let saved = see(app.staticTexts["Draft saved"])
        let keyboard = see(app.keyboards.firstMatch)
        XCTAssertLessThanOrEqual(saved.frame.maxY, keyboard.frame.minY)
        shot("draft-saved-above-keyboard")

        app.terminate()
        openQuickEntry()
        XCTAssertEqual(see(app.textViews["Title"]).value as? String, "Draft through shortcut")
        tap("Cancel")
        XCTAssertTrue(app.textViews["Title"].waitForNonExistence(timeout: 5))

        app.terminate()
        openQuickEntry()
        XCTAssertEqual(see(app.buttons["destination"]).label, "Unfiled")
        XCTAssertTrue(see(app.buttons["Switch to note"]).isHittable)
        tap("Cancel")
        XCTAssertTrue(app.textViews["Title"].waitForNonExistence(timeout: 5))

        openNotes()
        XCTAssertTrue(see(app.buttons["activity"]).isHittable)
        XCTAssertEqual(see(app.buttons["create"]).label, "New note")
        tap("create")
        see(app.textViews["Title"])
        XCTAssertFalse(app.buttons["Reminder"].exists)
        tap("Cancel")
    }

    func testCaptureDestinationsAndReminderPicker() {
        continueAfterFailure = false
        app.launchArguments = ["-captureDestinations"]
        app.launchEnvironment = ["NEXT_FAULT": "capture-destinations"]
        app.launch()
        defer { app.terminate() }

        func destinations() {
            tapSettled("destination")
            XCTAssertTrue(app.keyboards.firstMatch.waitForNonExistence(timeout: 5))
            see(app.descendants(matching: .any)["filing-title"])
        }

        func startQuickEntry() {
            openQuickEntry()
            see(app.textViews["Title"])
            XCTAssertTrue(app.keyboards.firstMatch.waitForExistence(timeout: 5))
        }

        startQuickEntry()
        destinations()
        tapSettled("Home")
        destinations()
        tapSettled("Atlas")
        XCTAssertEqual(see(app.buttons["destination"]).label, "Atlas · Home")
        see(app.textViews["Title"]).tap()
        app.typeText("Area selected first")
        tap("Save")
        XCTAssertTrue(app.textViews["Title"].waitForNonExistence(timeout: 5))

        startQuickEntry()
        XCTAssertEqual(see(app.buttons["destination"]).label, "Unfiled")
        destinations()
        tapSettled("Atlas")
        destinations()
        tapSettled("Home")
        see(app.textViews["Title"]).tap()
        app.typeText("Project selected first")
        see(app.staticTexts["Draft saved"])
        app.terminate()
        app.launch()
        XCTAssertEqual(see(app.buttons["destination"]).label, "Atlas · Home")
        shot("recovered-project-and-area")
        tap("Save")
        XCTAssertTrue(app.textViews["Title"].waitForNonExistence(timeout: 5))

        startQuickEntry()
        destinations()
        tapSettled("Home")
        destinations()
        tapSettled("Studio")
        XCTAssertEqual(see(app.buttons["destination"]).label, "Studio · Work")
        destinations()
        see(app.staticTexts["Area · Work (inherited from project)"])
        XCTAssertFalse(app.buttons["Home"].exists)
        tap("Back")
        see(app.textViews["Title"]).tap()
        app.typeText("Inherits Work")
        tap("Save")
        XCTAssertTrue(app.textViews["Title"].waitForNonExistence(timeout: 5))

        tap("tab-All tasks")
        tap("view-Reminders")
        tap("create")
        let includeTime = see(app.switches["Include time"])
        XCTAssertEqual(includeTime.value as? String, "0")
        includeTime.tap()
        XCTAssertEqual(includeTime.value as? String, "1")
        includeTime.tap()
        tap("Tomorrow")
        tap("Today")
        shot("reminders-capture-picker")
        tap("Set reminder")
        see(app.textViews["Title"]).tap()
        app.typeText("From Reminders")
        tap("Save")
        XCTAssertTrue(app.textViews["Title"].waitForNonExistence(timeout: 5))
        tap("tab-Next")
        see(app.buttons["From Reminders"])

        tap("From Reminders")
        expandDetails()
        tap("detail-area")
        tap("Home")
        XCTAssertEqual(see(app.buttons["detail-area"]).label, "Area, Home")
        tap("detail-project")
        tap("Studio")
        see(app.staticTexts["Work · via project"])
        XCTAssertFalse(app.buttons["detail-area"].exists)
        shot("filed-task-detail")
        tap("Back")

        tap("tab-All tasks")
        waitForPush()
        XCTAssertEqual(see(app.descendants(matching: .any)["page"]).label, "Reminders")
        tap("create")
        tap("Cancel reminder picker")
        see(app.buttons["Reminder"])
        tap("Cancel")
    }

    func testBatchRollbackAndStaleReminders() {
        continueAfterFailure = false
        app.launchArguments = ["-writeRecovery"]
        app.launchEnvironment = ["NEXT_FAULT": "write-recovery"]
        app.launch()
        defer { app.terminate() }
        tap("tab-All tasks")
        tap("view-All")
        tap("Select")
        tap("Select Batch A")
        tap("Select Batch B")
        tap("Actions")
        tap("Assign selection")
        see(app.textViews["Name"]).tap()
        app.typeText("Riley")
        tap("Assign")
        see(app.staticTexts["Couldn’t save. Try again."])
        XCTAssertEqual(see(app.textViews["Name"]).value as? String, "Riley")
        shot("batch-rollback")
        tap("Retry batch")
        XCTAssertTrue(app.textViews["Name"].waitForNonExistence(timeout: 5))

        tap("Replace a reminder")
        expandDetails()
        tap("schedule")
        tap("Day only")
        tap("Set reminder")
        see(app.staticTexts["Current reminder · 2035-06-11"])
        see(app.staticTexts["Your reminder · 2035-06-10"])
        shot("stale-reminder")
        tap("Replace reminder")
        XCTAssertTrue(app.buttons["Replace reminder"].waitForNonExistence(timeout: 5))
        tap("Back")

        tap("Clear a reminder")
        expandDetails()
        tap("schedule")
        tap("Clear reminder")
        see(app.staticTexts["Current reminder · 2035-06-11"])
        see(app.staticTexts["Your reminder · Off"])
        see(app.buttons["Clear current reminder"])
        tap("Cancel")
    }

    func testThreadSeen() {
        continueAfterFailure = false
        app.launchArguments = ["-threadSeen"]
        app.launchEnvironment = ["NEXT_FAULT": "thread-seen"]
        app.launch()
        defer { app.terminate() }
        openNotes()
        tap("Window")
        see(app.staticTexts["Final update"])
        tap("activity")
        see(app.buttons["activity-Unseen"])
        tap("Cancel")
        see(app.staticTexts["Final update"])
        tap("view-settings")
        tap("status")
        see(app.staticTexts["On iPhone"])
        tap("Back")
        tap("Done")
        see(app.staticTexts["Final update"])
        tap("Done")
        waitForPush()
        let all = see(app.buttons["Mark all as seen"])
        XCTAssertTrue(all.isHittable)
        XCTAssertEqual(app.buttons.matching(identifier: "Mark all as seen").count, 1)
        XCTAssertLessThanOrEqual(all.frame.maxY, see(app.textViews["Message"]).frame.minY)
        let checks = app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", "Mark note as seen:"))
        XCTAssertEqual(checks.count, 3)
        shot("thread-unseen")
        all.tap()
        XCTAssertTrue(all.waitForNonExistence(timeout: 4))
        XCTAssertEqual(checks.count, 0)
        see(app.buttons["Final update"])
        app.terminate()
        app.launch()
        tap("activity")
        see(app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", "Mark update as seen: Desk")).firstMatch)
        XCTAssertFalse(app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", "Mark update as seen: Window")).firstMatch.exists)
    }

    func testEmptyNextWithoutCandidates() {
        continueAfterFailure = false
        app.launchArguments = ["-emptyNext"]
        app.launch()
        defer { app.terminate() }
        see(app.buttons["Browse Library"])
        XCTAssertFalse(app.buttons["Start review"].exists)
        XCTAssertFalse(app.buttons["Continue review"].exists)
        shot("empty-next-library")
        tap("Browse Library")
        see(app.buttons["view-All"])
    }

    func testReviewStartPerformance() {
        continueAfterFailure = false
        app.launchArguments = ["-reviewPerformance", "-manualSync"]
        app.launchEnvironment = ["NEXT_FAULT": "review-performance"]
        app.launch()
        defer { app.terminate() }
        let start = see(app.buttons["Start review"])
        let began = ProcessInfo.processInfo.systemUptime
        start.tap()
        see(app.descendants(matching: .any)["review-title"])
        print("NEXT_REVIEW_FIRST_CARD_MS \((ProcessInfo.processInfo.systemUptime - began) * 1000)")
    }

    func testAttentionAndNoteConflict() {
        continueAfterFailure = false
        app.launchArguments = ["-attention"]
        app.launchEnvironment = ["NEXT_FAULT":"attention"]
        app.launch()
        defer { app.terminate() }
        tap("activity")
        XCTAssertTrue(see(app.buttons["activity-Unseen"]).isSelected)
        let title = see(app.descendants(matching: .any)["activity-title"])
        XCTAssertEqual(title.label, "Activity")
        XCTAssertEqual(title.frame.midX, app.frame.midX, accuracy: 1)
        let acknowledge = app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", "Mark update as seen: Window"))
        see(acknowledge.firstMatch)
        // Rune exposes only the visible rows. Count distinct events across
        // the viewport, including on phones where the sheet clips the oldest.
        func windowUpdates() -> Set<String> {
            Set(acknowledge.allElementsBoundByIndex.map(\.identifier))
        }
        var updates = windowUpdates()
        for _ in 0..<3 where updates.count < 3 {
            app.swipeUp()
            updates.formUnion(windowUpdates())
        }
        XCTAssertEqual(updates.count, 3)
        shot("populated-unseen")
        tap("Cancel")
        tap("tab-Search")
        see(app.textViews["Search tasks"]).tap()
        app.typeText("Original")
        tap("Original note")
        tapSettled("Next note")
        see(app.staticTexts["First update"])
        tapSettled("Previous note")
        see(app.staticTexts["Original note"])
        tap("Edit")
        appendToTitle(" revised")
        let draft = see(app.textViews["Title"]).value as? String
        tap("Save")
        see(app.staticTexts.containing(NSPredicate(format: "label CONTAINS %@", "Version from another writer")).firstMatch)
        XCTAssertEqual(see(app.textViews["Title"]).value as? String, draft)
        shot("note-conflict")
        tap("Replace")
        see(app.staticTexts[draft!])
        tap("Done")
        func showDetails() {
            // Opening an entry scrolls it into view, which can hide the disclosure.
            if !app.buttons["detail-fields"].exists { app.swipeDown() }
            see(app.buttons["detail-fields"])
        }
        showDetails()
        tap("Back")
        openNotes()
        see(app.textViews["Filter notes by text"]).tap()
        app.typeText("Middle update\n")
        tap("Select")
        tap("Select all matches")
        tap("Copy matches")
        tap("Cancel")
        tap("Window")
        see(app.staticTexts["Middle update"])
        tap("Done")
        XCTAssertTrue(see(app.buttons["entry-update-1"]).isHittable)
        showDetails()
        tap("Back")
        XCTAssertEqual(see(app.textViews["Filter notes by text"]).value as? String, "Middle update")
        tap("Window")
        tap("Done")
        waitForPush()
        func checkOtherUpdates() {
            let first = app.buttons["seen-note-update-0"]
            if !first.exists { app.swipeDown() }
            see(first)
            let last = app.buttons["seen-note-update-2"]
            if !last.exists { app.swipeUp() }
            see(last)
        }
        tapSettled("seen-note-update-1")
        XCTAssertTrue(app.buttons["seen-note-update-1"].waitForNonExistence(timeout: 5))
        checkOtherUpdates()
        shot("one-update-seen")
        app.terminate()
        app.launch()
        openNotes()
        tap("Window")
        tap("Done")
        waitForPush()
        XCTAssertFalse(app.buttons["seen-note-update-1"].exists)
        checkOtherUpdates()
        tap("Back")
        tap("tab-Review")
        see(app.descendants(matching: .any)["page"])
        shot("review-start")
        tap("tab-Next")
        see(app.buttons["Browse Library"])
        shot("empty-next-start")
        tap("tab-Review")
        see(app.descendants(matching: .any)["review-title"])
        XCTAssertFalse(app.buttons["Start review"].exists)
        if app.buttons["Wall"].exists { tap("Wall") }
        XCTAssertEqual(see(app.descendants(matching: .any)["review-title"]).label, "Wall")
        shot("review-candidates")
        tap("tab-Next")
        tap("Continue review")
        XCTAssertEqual(see(app.descendants(matching: .any)["review-title"]).label, "Wall")
        tap("Send to Next")
        func revealReturn() {
            let control = app.buttons["Return Wall"]
            if !control.exists || control.frame.maxY > app.buttons["tab-Review"].frame.minY {
                app.swipeUp()
            }
            see(control)
        }
        see(app.buttons["Undo decision"])
        revealReturn()
        app.terminate()
        app.launch()
        see(app.buttons["Wall"])
        tap("tab-Review")
        see(app.descendants(matching: .any)["page"])
        revealReturn()
        tapSettled("Return Wall")
        XCTAssertTrue(app.buttons["Return Wall"].waitForNonExistence(timeout: 5))

        tap("tab-Next")
        tap("view-settings")
        tap("Choose focus")
        tap("Work")
        tap("activity")
        XCTAssertFalse(acknowledge.firstMatch.exists)
        see(app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", "Mark update as seen: Desk")).firstMatch)
        see(app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", "Mark update as seen: Lamp")).firstMatch)
        shot("activity-mark-all")
        tap("Mark all as seen")
        XCTAssertTrue(see(app.buttons["activity-All activity"]).isSelected)
        see(app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", "Desk · Local agent")).firstMatch)
        see(app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", "Lamp · Local agent")).firstMatch)
        XCTAssertFalse(app.buttons["Mark all as seen"].exists)
        tap("activity-Unseen")
        see(app.staticTexts["You’re caught up"])
        tap("Cancel")
        tap("view-settings")
        tap("Choose focus")
        tap("Everything")
        tap("activity")
        XCTAssertEqual(acknowledge.count, 2)
        tap("Mark all as seen")
        XCTAssertTrue(see(app.buttons["activity-All activity"]).isSelected)
        app.terminate()
        app.launch()
        tap("activity")
        see(app.staticTexts["You’re caught up"])
    }

    func testOfflineLibrary() {
        continueAfterFailure = false
        app.launch()
        defer { app.terminate() }
        tap("create")
        enter("Call Sam")
        tap("Call Sam")
        expandDetails()
        see(app.buttons["Remove from Next"])
        shot("detail")
        tap("Edit")
        appendToTitle(" today")
        tap("Save")
        see(app.buttons["rename"])
        tap("Remove from Next")
        see(app.buttons["Make Next"])
        tap("Back")
        XCTAssertFalse(app.buttons["Call Sam today"].exists)
        tap("tab-All tasks")
        tap("view-All")
        tap("Call Sam today")
        expandDetails()
        tap("Make Next")
        see(app.buttons["Remove from Next"])
        see(app.textViews["Message"]).tap()
        app.typeText("First message\n")
        see(app.buttons["First message"])
        app.typeText("Second message")
        tap("send-message")
        see(app.buttons["Second message"])
        shot("messages")
        tap("Back")
        openNotes()
        see(app.buttons["Call Sam today"])
        shot("notes-overview")
        tap("Call Sam today")
        tap("Done")
        tap("First message")
        see(app.staticTexts["First message"])
        tap("Edit")
        appendToTitle(" revised")
        tap("Save")
        see(app.staticTexts["First message revised"])
        tap("Done")
        see(app.buttons["First message revised"])
        see(app.textViews["Message"]).tap()
        app.typeText("Unsent reply")
        tap("Back")
        tap("tab-Search")
        see(app.descendants(matching: .any)["Search tasks"].firstMatch).tap()
        app.typeText("Sam")
        tap("Call Sam today")
        tap("Back")
        see(app.buttons["Call Sam today"])
        tap("Clear")
        XCTAssertTrue(app.keyboards.firstMatch.waitForNonExistence(timeout: 4))
        tap("tab-Next")
        see(app.otherElements["page"])
        XCTAssertFalse(app.buttons["Clear"].exists)
        openQuickEntry()
        see(app.buttons["Unfiled"])
        focusTitle()
        app.typeText("Buy tea")
        tap("Switch to note")
        tap("Switch to task")
        see(app.buttons["Unfiled"])
        tap("Save")
        XCTAssertTrue(app.textViews["Title"].waitForNonExistence(timeout: 5))
        XCTAssertFalse(app.buttons["Buy tea"].exists)
        tap("tab-All tasks")
        waitForLibraryDirectory()
        tap("view-All")
        see(app.buttons["Buy tea"])
        tap("create")
        focusTitle()
        app.typeText("Resume this")
        see(app.staticTexts["Draft saved"])
        app.terminate()
        app.launch()
        see(app.textViews["Title"])
        tap("Save")
        XCTAssertTrue(app.textViews["Title"].waitForNonExistence(timeout: 5))
        tap("tab-All tasks")
        tap("view-All")
        see(app.buttons["Resume this"])
        see(app.buttons["Buy tea"])
        see(app.buttons["Call Sam today"])
        shot("library")
        tap("Call Sam today")
        waitForPush()
        see(app.textViews["Message"]).tap()
        tap("send-message")
        see(app.buttons["Unsent reply"])
        tap("Back")
        XCTAssertTrue(app.keyboards.firstMatch.waitForNonExistence(timeout: 4))
        tap("tab-Search")
        see(app.descendants(matching: .any)["Search tasks"].firstMatch).tap()
        app.typeText("revised")
        tap("First message revised")
        see(app.staticTexts["First message revised"])
        tap("Done")
        see(app.buttons["First message revised"])
        shot("search")
    }

    func testWork() {
        continueAfterFailure = false
        app.launchArguments = ["-projectCopy"]
        app.launch()
        defer { app.terminate() }
        tap("view-settings")
        tap("Choose focus")
        tap("New area")
        enter("Work")
        tap("create")
        see(app.buttons["Work"])
        enter("Design review")
        see(app.buttons["Design review"])
        tap("tab-All tasks")
        tap("New project")
        enter("Field Guide")
        tap("create")
        see(app.buttons["Field Guide · Work"])
        enter("Cover art")
        tap("tab-Search")
        see(app.textViews["Search tasks"]).tap()
        app.typeText("Cover")
        see(app.buttons["Cover art"])
        shot("search-results")
        tap("tab-All tasks")
        XCTAssertEqual(see(app.descendants(matching: .any)["page"]).label, "Field Guide")
        see(app.buttons["page"])
        see(app.buttons["Cover art"])
        shot("library-return")
        tap("tab-Search")
        XCTAssertEqual(see(app.textViews["Search tasks"]).value as? String, "Cover")
        see(app.buttons["Cover art"])
        tap("tab-All tasks")
        tap("Cover art")
        expandDetails()
        see(app.staticTexts["Work · via project"])
        tap("Back")
        tap("page")
        see(app.buttons["project-fields"])
        XCTAssertFalse(app.buttons["Change project area"].exists)
        focusComposer()
        app.typeText("Printer confirmed\n")
        see(app.buttons["Printer confirmed"])
        tap("Back")
        openQuickEntry()
        see(app.buttons["Unfiled"])
        enter("Personal")
        XCTAssertFalse(app.buttons["Personal"].exists)
        tap("Back")
        tap("New project")
        enter("Studio")
        tap("Back")
        XCTAssertLessThan(see(app.buttons["Field Guide"]).frame.midY, see(app.buttons["Studio"]).frame.midY)
        tap("Reorder")
        tap("Move Studio up")
        XCTAssertLessThan(see(app.buttons["Studio"]).frame.midY, see(app.buttons["Field Guide"]).frame.midY)
        tap("Done")
        shot("library-home")
        tap("view-All")
        see(app.buttons["Design review"])
        XCTAssertFalse(app.buttons["Personal"].exists)
        tap("view-settings")
        tap("Choose focus")
        tap("Everything")
        see(app.buttons["Personal"])
        tap("Make Next: Cover art")
        see(app.buttons["Remove from Next: Cover art"])
        tap("Remove from Next: Cover art")
        see(app.buttons["Make Next: Cover art"])
        shot("everything")
        openNotes()
        tap("Field Guide")
        tap("Open conversation")
        see(app.buttons["Printer confirmed"])
        tap("More")
        tap("Copy as Markdown")
        see(app.buttons["Printer confirmed"])
        tap("Back")
        tap("New note")
        enter("Book ideas\nRead these next")
        tap("Book ideas")
        tap("Open conversation")
        focusComposer()
        app.typeText("Start Friday\n")
        see(app.buttons["Start Friday"])
        shot("independent")
        tap("Back")
        XCTAssertTrue(app.keyboards.firstMatch.waitForNonExistence(timeout: 4))
        tap("tab-Search")
        see(app.textViews["Search tasks"]).tap()
        app.typeText("zznomatches")
        see(app.staticTexts["No matches"])
        tap("Clear")
        XCTAssertTrue(app.keyboards.firstMatch.waitForNonExistence(timeout: 4))
        see(app.textViews["Search tasks"]).tap()
        app.typeText("Guide")
        tap("Field Guide")
        see(app.buttons["Cover art"])
        tap("Back")
        see(app.buttons["Field Guide"])
    }

    func testRecovery() {
        continueAfterFailure = false
        app.launchArguments = ["-recovery"]
        app.launchEnvironment = ["NEXT_FAULT":"locked"]
        app.launch()
        defer { app.terminate() }
        tap("create")
        focusTitle()
        app.typeText("Retry once")
        tapSettled("Save")
        XCTAssertTrue(app.staticTexts["Couldn’t save. Try again."].waitForExistence(timeout: 9))
        shot("locked")
        app.terminate()
        app.launchEnvironment = ["NEXT_FAULT":"cleanup"]
        app.launch()
        see(app.textViews["Title"])
        tap("Save")
        see(app.buttons["Retry once"])
        app.terminate()
        app.launchEnvironment = ["NEXT_FAULT":"closed"]
        app.launch()
        see(app.buttons["Retry once"])
        XCTAssertFalse(app.textViews["Title"].exists)
        tap("view-settings")
        tap("Choose focus")
        tap("New project")
        enter("Archive")
        tap("tab-Search")
        tap("create")
        tapSettled("Unfiled")
        focusTitle()
        app.typeText("Refile me")
        tapSettled("destination")
        tapSettled("Archive")
        tap("Save")
        see(app.staticTexts["Destination unavailable. Choose another."])
        see(app.buttons["Unavailable project"])
        tapSettled("destination")
        XCTAssertTrue(app.keyboards.firstMatch.waitForNonExistence(timeout: 4))
        see(app.descendants(matching: .any)["filing-title"])
        tapSettled("Unfiled")
        tap("Save")
        see(app.buttons["Refile me"])
        tap("tab-All tasks")
        XCTAssertEqual(see(app.descendants(matching: .any)["page"]).label, "Library")
        XCTAssertFalse(app.buttons["Project notes"].exists)
        tap("create")
        tapSettled("Unfiled")
        focusTitle()
        app.typeText("Discard me")
        see(app.staticTexts["Draft saved"])
        tap("Cancel")
        XCTAssertTrue(app.textViews["Title"].waitForNonExistence(timeout: 5))
        app.terminate()
        app.launchEnvironment = [:]
        app.launch()
        tap("tab-All tasks")
        tap("view-All")
        XCTAssertFalse(app.buttons["Discard me"].exists)
        see(app.buttons["Refile me"])
    }

    func testScrolling() {
        continueAfterFailure = false
        app.launchArguments = ["-navigation"]
        app.launchEnvironment = ["NEXT_FAULT":"navigation"]
        app.launch()
        defer { app.terminate() }
        see(app.buttons["Row 45"])
        for _ in 0..<3 { app.swipeUp(velocity: .slow) }
        XCTAssertTrue(app.buttons["Row 45"].waitForNonExistence(timeout: 4))
        // A swipe can finish while the list is coasting. Keep the identity and
        // position from the same settled snapshot, never a recycled row index.
        var prior: (String, CGFloat)?
        let stopped = NSPredicate { _, _ in
            let rows = self.app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", "Row "))
            guard let row = rows.allElementsBoundByIndex.first(where: {
                abs($0.frame.midY - self.app.frame.midY) < 70
            }) else { return false }
            let current = (row.label, row.frame.midY)
            defer { prior = current }
            return prior?.0 == current.0 && prior?.1 == current.1
        }
        let ready = XCTNSPredicateExpectation(predicate: stopped, object: app)
        XCTAssertEqual(XCTWaiter.wait(for: [ready], timeout: 6), .completed)
        guard let (label, position) = prior else { return XCTFail("No visible rows") }
        shot("scroll")
        openNotes()
        tap("tab-Next")
        XCTAssertEqual(see(app.buttons[label]).frame.midY, position, accuracy: 2)
        tap(label)
        XCTAssertEqual(see(app.buttons["rename"]).label, label)
        waitForPush()
        // Start at the leading edge and keep the gesture horizontal.
        let edge = app.coordinate(withNormalizedOffset: CGVector(dx: 0.002, dy: 0.46))
        let end = edge.withOffset(CGVector(dx: app.frame.width * 0.7, dy: 0))
        edge.press(forDuration: 0.01, thenDragTo: end, withVelocity: .fast, thenHoldForDuration: 0)
        XCTAssertTrue(app.buttons["rename"].waitForNonExistence(timeout: 4))
        XCTAssertEqual(see(app.buttons[label]).frame.midY, position, accuracy: 2)
        tap(label)
        waitForPush()
        tap("Back")
        XCTAssertEqual(see(app.buttons[label]).frame.midY, position, accuracy: 2)
    }

    func testDragOrder() {
        continueAfterFailure = false
        app.launchArguments = ["-ordering"]
        app.launchEnvironment = ["NEXT_FAULT":"parity"]
        app.launch()
        defer { app.terminate() }
        func openTeam() {
            tap("view-settings")
            tap("Choose focus")
            tap("Team")
            waitForPush()
        }
        func drag(_ title: String, to target: String, above: Bool = false) {
            var last = CGRect.null
            let settled = NSPredicate { _, _ in
                let source = self.app.buttons[title]
                let frame = source.frame
                defer { last = frame }
                return frame == last && source.isHittable && self.app.buttons[target].isHittable
            }
            let visible = XCTNSPredicateExpectation(predicate: settled, object: app)
            XCTAssertEqual(XCTWaiter.wait(for: [visible], timeout: 4), .completed)
            let end = see(app.buttons[target]).coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: above ? 0.2 : 0.8))
            let start = see(app.buttons[title]).coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5))
            start.press(forDuration: 1, thenDragTo: end, withVelocity: .slow, thenHoldForDuration: 0.3)
            let moved = NSPredicate { _, _ in
                let delta = self.app.buttons[title].frame.midY - self.app.buttons[target].frame.midY
                return above ? delta < 0 : delta > 0
            }
            let ready = XCTNSPredicateExpectation(predicate: moved, object: app)
            if XCTWaiter.wait(for: [ready], timeout: 4) != .completed {
                shot("drag-failed")
                XCTFail("Expected \(title) \(above ? "above" : "below") \(target)")
            }
        }
        openTeam()
        tap("view-settings")
        tap("Filter and sort")
        shot("task-sort")
        tap("Updated")
        see(app.buttons["A"])
        drag("D", to: "A", above: true)
        drag("D", to: "C")
        drag("A", to: "B")
        XCTAssertLessThan(see(app.buttons["B"]).frame.midY, see(app.buttons["A"]).frame.midY)
        tap("Select")
        tap("Select A")
        tap("Select C")
        drag("C", to: "D")
        XCTAssertLessThan(see(app.buttons["D"]).frame.midY, see(app.buttons["A"]).frame.midY)
        app.terminate()
        app.launch()
        openTeam()
        let positions = ["B", "D", "A", "C"].map { see(app.buttons[$0]).frame.midY }
        XCTAssertEqual(positions, positions.sorted())
        shot("drag-order")
        tap("Back")
        waitForLibraryDirectory()
        tap("new-project")
        enter("Studio")
        tap("Back")
        waitForLibraryDirectory()
        let studioFirst = see(app.buttons["Studio"]).frame.midY < see(app.buttons["Team"]).frame.midY
        drag(studioFirst ? "Studio" : "Team", to: studioFirst ? "Team" : "Studio")
        shot("drag-project")
    }

    func testOrganizationAndSelection() {
        continueAfterFailure = false
        app.launchArguments = ["-parity"]
        app.launchEnvironment = ["NEXT_FAULT":"parity"]
        app.launch()
        defer { app.terminate() }
        tap("view-settings")
        tap("Choose focus")
        tap("Team")
        tap("Project settings")
        XCTAssertFalse(app.buttons["Close project"].exists)
        tapSettled("Change project area")
        tap("Home")
        see(app.buttons["project-fields"])
        tap("Back")
        tap("A")
        expandDetails()
        see(app.staticTexts["Home · via project"])
        tap("Back")
        tap("view-settings")
        tap("Choose focus")
        tap("Work")
        XCTAssertEqual(see(app.descendants(matching: .any)["page"]).label, "Library")
        XCTAssertFalse(app.buttons["Project notes"].exists)
        tap("view-settings")
        tap("Choose focus")
        tap("Everything")
        tap("project-team")
        tap("Select")
        tap("Select A")
        tap("Select C")
        tap("Actions")
        tap("Reorder selection")
        tap("After D")
        XCTAssertLessThan(see(app.buttons["B"]).frame.midY, see(app.buttons["D"]).frame.midY)
        XCTAssertLessThan(app.buttons["D"].frame.midY, see(app.buttons["A"]).frame.midY)
        XCTAssertLessThan(app.buttons["A"].frame.midY, see(app.buttons["C"]).frame.midY)
        shot("project-custom-order")
        app.terminate()
        app.launch()
        tap("view-settings")
        tap("Choose focus")
        tap("Team")
        XCTAssertLessThan(see(app.buttons["D"]).frame.midY, see(app.buttons["A"]).frame.midY)
        tap("Select")
        for title in ["A", "B", "C", "D"] { tap("Select \(title)") }
        tap("Actions")
        tap("Complete")
        see(app.buttons["Undo completion: A"])
        tap("view-settings")
        tap("Project settings")
        tapSettled("Close project")
        tap("library-more")
        tap("view-History")
        see(app.staticTexts["Team"])
        shot("closed-project")
        tap("View project history")
        XCTAssertEqual(see(app.descendants(matching: .any)["page"]).label, "Team")
        see(app.buttons["A"])
        see(app.buttons["D"])
        tap("Back")
        tap("Reopen project")
        XCTAssertTrue(app.buttons["Reopen project"].waitForNonExistence(timeout: 5))
        tap("Back")
        tap("view-settings")
        tap("Choose focus")
        tap("Team")
        XCTAssertFalse(app.buttons["A"].exists)
        tap("Back")
        openQuickEntry()
        enter("Delete sample")
        tap("view-All")
        let complete = see(app.buttons["Complete Delete sample"])
        let landed = NSPredicate { _, _ in
            let control = self.app.buttons["Complete Delete sample"]
            let title = self.app.buttons["Delete sample"].frame
            return control.isHittable && control.frame.maxX <= title.minX && self.app.frame.contains(title)
        }
        let ready = XCTNSPredicateExpectation(predicate: landed, object: complete)
        XCTAssertEqual(XCTWaiter.wait(for: [ready], timeout: 4), .completed)
        complete.tap()
        tap("Undo completion: Delete sample")
        tap("Delete sample")
        waitForPush()
        tap("More")
        tap("Drop task")
        tap("Browse")
        tap("Dropped")
        tap("Delete sample")
        tap("More")
        tap("Delete task")
        tap("Cancel")
        XCTAssertEqual(see(app.descendants(matching: .any)["task-title"]).label, "Delete sample")
        tap("More")
        tap("Delete task")
        tap("Delete permanently")
        see(app.staticTexts["Changed elsewhere. Review the current version."])
        tap("Cancel")
        see(app.buttons["Saved while the preview was open"])
        tap("More")
        tap("Delete task")
        tap("Delete permanently")
        XCTAssertTrue(app.buttons["Delete sample"].waitForNonExistence(timeout: 5))
    }
}
