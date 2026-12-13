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

extension RecorderTests {
  func testFoamAndOptical() {
    let app = XCUIApplication()
    app.launch()
    let ball = app.buttons["ballProfile"]
    XCTAssertTrue(ball.waitForExistence(timeout: 10))
    ball.tap()
    let foam = app.segmentedControls.buttons["Foam"]
    XCTAssertTrue(foam.waitForExistence(timeout: 5))
    foam.tap()
    app.buttons["applyProfile"].tap()
    let lock = app.buttons["primary"]
    XCTAssertTrue(lock.waitForExistence(timeout: 5))
    XCTAssertTrue(
      app.staticTexts.containing(NSPredicate(format: "label CONTAINS '9.0 g'")).firstMatch
        .waitForExistence(timeout: 5))
    lock.tap()
    XCTAssertTrue(app.buttons["Adjust alignment"].waitForExistence(timeout: 4))
    lock.tap()
    XCTAssertTrue(app.buttons["save"].waitForExistence(timeout: 20))
    let foamResult = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
    foamResult.name = "Foam result"
    foamResult.lifetime = .keepAlways
    add(foamResult)
    if app.buttons["projectedFlight"].exists {
      app.buttons["projectedFlight"].tap()
      XCTAssertTrue(app.navigationBars["Simulated regulation ball"].waitForExistence(timeout: 4))
      let plot = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
      plot.name = "Regulation flight"
      plot.lifetime = .keepAlways
      add(plot)
      app.segmentedControls.buttons["Top"].tap()
      app.buttons["Done"].tap()
    }
    app.buttons["save"].tap()
    app.buttons["examples"].tap()
    let dotted = app.buttons["Dotted foam"]
    XCTAssertTrue(dotted.waitForExistence(timeout: 5))
    dotted.tap()
    lock.tap()
    XCTAssertTrue(app.buttons["Adjust alignment"].waitForExistence(timeout: 4))
    lock.tap()
    XCTAssertTrue(app.buttons["save"].waitForExistence(timeout: 20))
    let optical = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
    optical.name = "Optical result"
    optical.lifetime = .keepAlways
    add(optical)
    app.buttons["save"].tap()
    app.buttons["library"].tap()
    let entry = app.buttons.matching(
      NSPredicate(format: "label CONTAINS 'Synthetic replay · Dotted foam'")
    ).firstMatch
    XCTAssertTrue(entry.waitForExistence(timeout: 5))
    entry.tap()
    XCTAssertTrue(app.buttons["save"].waitForExistence(timeout: 4))
  }
}
