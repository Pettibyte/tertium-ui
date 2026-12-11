// Tests the generated portfolio on iOS, without changing its shared screens or rules.
#if TERTIUM_PORTFOLIO_TEST
import XCTest

final class PortfolioUITests: XCTestCase {
    @MainActor
    func testGridActionsAndAdaptiveLayout() {
        // The same grid renders cards in portrait and columns when there is enough width.
        let app = XCUIApplication(bundleIdentifier: "org.tertium.portfolio-check")
        XCUIDevice.shared.orientation = .portrait
        defer { XCUIDevice.shared.orientation = .portrait }
        app.launch()
        let open = button("Open holding: Northwind Index", app: app)
        XCTAssertTrue(open.waitForExistence(timeout: 15))
        XCTAssertFalse(app.staticTexts["Units"].exists)
        capture("01-grid-cards", app: app)

        XCUIDevice.shared.orientation = .landscapeLeft
        let landscape = XCTNSPredicateExpectation(predicate: NSPredicate { _, _ in
            app.frame.width > app.frame.height
        }, object: nil)
        XCTAssertEqual(XCTWaiter.wait(for: [landscape], timeout: 10), .completed)
        let header = app.staticTexts["Units"]
        advance(to: header, in: app)
        let firstRow = app.staticTexts["Northwind Index"]
        let secondRow = app.staticTexts["Harbor Bonds"]
        let removeWide = button("Remove holding: Harbor Bonds", app: app)
        // Frame checks catch horizontal clipping even if the controls appear in the accessibility tree.
        for element in [header, app.staticTexts["Market value"], firstRow, secondRow, open, removeWide] {
            XCTAssertTrue(element.exists)
            XCTAssertGreaterThanOrEqual(element.frame.minX, app.frame.minX)
            XCTAssertLessThanOrEqual(element.frame.maxX, app.frame.maxX)
        }
        // Capture the display, not the app-window snapshot, after the landscape layout settles.
        let screenshot = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        screenshot.name = "02-grid-table"
        screenshot.lifetime = .keepAlways
        add(screenshot)
        advance(to: open, in: app)
        open.tap()
        XCTAssertTrue(app.staticTexts["Northwind Index"].waitForExistence(timeout: 8))
        capture("03-holding-detail", app: app)
        button("Back", app: app).tap()
        XCUIDevice.shared.orientation = .portrait
        let remove = button("Remove holding: Harbor Bonds", app: app)
        advance(to: remove, in: app)
        remove.tap()
        XCTAssertTrue(remove.waitForNonExistence(timeout: 8))
        XCTAssertFalse(app.staticTexts["host-error"].exists)
    }

    @MainActor
    func testPlotAndLocalizedValidation() {
        // Rust keeps the error code and draft separate while it updates display strings.
        let app = XCUIApplication(bundleIdentifier: "org.tertium.portfolio-check")
        XCUIDevice.shared.orientation = .portrait
        app.launch()
        let late = button("January 12–31, 2025", app: app)
        advance(to: late, in: app)
        late.tap()
        let summary = app.staticTexts.matching(NSPredicate(format: "label BEGINSWITH %@", "3 observations.")).firstMatch
        advance(to: summary, in: app)
        XCTAssertTrue(summary.exists)
        capture("04-performance-range", app: app)
        let february = button("February 2025", app: app)
        advance(to: february, in: app, towardTop: true)
        february.tap()
        let empty = app.staticTexts["No observations in this range."]
        advance(to: empty, in: app)
        XCTAssertTrue(empty.exists)

        let field = app.textFields.firstMatch
        advance(to: field, in: app)
        field.tap()
        field.typeText("ABC")
        let check = button("Check note", app: app)
        advance(to: check, in: app)
        check.tap()
        XCTAssertTrue(app.staticTexts["Enter at least six characters."].waitForExistence(timeout: 8))
        capture("05-english-validation", app: app)

        let german = app.buttons.matching(NSPredicate(format: "label CONTAINS %@", "Deutsch")).firstMatch
        advance(to: german, in: app, towardTop: true)
        german.tap()
        button("Apply language", app: app).tap()
        XCTAssertTrue(app.staticTexts["Depotübersicht"].waitForExistence(timeout: 8))
        let error = app.staticTexts["Geben Sie mindestens sechs Zeichen ein."]
        advance(to: error, in: app)
        XCTAssertTrue(error.exists)
        XCTAssertEqual(field.value as? String, "ABC")
        XCTAssertFalse(app.staticTexts["host-error"].exists)
        capture("06-german-validation", app: app)
    }

    @MainActor
    private func button(_ label: String, app: XCUIApplication) -> XCUIElement {
        // Use the rendered accessible name for standard and custom buttons.
        app.buttons.matching(NSPredicate(format: "label == %@", label)).firstMatch
    }

    @MainActor
    private func advance(to element: XCUIElement, in app: XCUIApplication, towardTop: Bool = false) {
        // Scroll only until the element can be reached on a narrow display.
        for _ in 0..<8 where !element.isHittable {
            if towardTop { app.swipeDown() } else { app.swipeUp() }
        }
        XCTAssertTrue(element.isHittable)
    }

    @MainActor
    private func capture(_ name: String, app: XCUIApplication) {
        // Store screenshot evidence in the same xcresult as the verification.
        let image = XCTAttachment(screenshot: app.screenshot())
        image.name = name
        image.lifetime = .keepAlways
        add(image)
    }
}
#endif
