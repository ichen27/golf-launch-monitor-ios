import XCTest

final class RecorderTests: XCTestCase {
  func testReplayAndSave() {
    let app = XCUIApplication()
    app.launch()
    let lock = app.buttons["primary"]
    XCTAssertTrue(lock.waitForExistence(timeout: 10))
    let arrow = app.otherElements["Target direction"]
    XCTAssertTrue(arrow.exists)
    if arrow.exists {
      let start = arrow.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5))
      start.press(forDuration: 0.1, thenDragTo: start.withOffset(CGVector(dx: 14, dy: -4)))
    }
    lock.tap()
    XCTAssertTrue(app.buttons["Adjust alignment"].waitForExistence(timeout: 4))
    app.buttons["primary"].tap()
    XCTAssertTrue(app.buttons["save"].waitForExistence(timeout: 20))
    let shot = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
    shot.lifetime = .keepAlways
    shot.name = "Replay results"
    add(shot)
    app.buttons["frames"].tap()
    XCTAssertTrue(app.buttons["Next frame"].waitForExistence(timeout: 4))
    app.buttons["Next frame"].tap()
    let inspection = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
    inspection.name = "Track"
    inspection.lifetime = .keepAlways
    add(inspection)
    XCTAssertFalse(app.staticTexts["Frame unavailable"].exists)
    app.buttons["Done"].tap()
    app.buttons["save"].tap()
    app.buttons["library"].tap()
    XCTAssertTrue(app.navigationBars["Saved shots"].waitForExistence(timeout: 5))
    XCTAssertGreaterThan(
      app.buttons.matching(NSPredicate(format: "label CONTAINS[c] 'Synthetic replay'")).count, 0)
  }
}
