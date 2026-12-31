import XCTest

#if targetEnvironment(simulator)
final class CameraLabUITests: XCTestCase {
  func testCameraLabFormatChoicesAndLibrary() {
    continueAfterFailure = false
    let app = XCUIApplication()
    app.launchArguments += ["-cameraLabFixture"]
    app.launch()
    XCTAssertTrue(app.buttons["morePlay"].waitForExistence(timeout: 12))
    app.buttons["morePlay"].tap()
    XCTAssertTrue(app.buttons["cameraLab"].waitForExistence(timeout: 5))
    app.buttons["cameraLab"].tap()
    let settings = app.buttons["labSettings"]
    XCTAssertTrue(settings.waitForExistence(timeout: 8))
    XCTAssertFalse(app.buttons["labRecord"].isEnabled)
    settings.tap()
    XCTAssertTrue(app.buttons["240 fps"].waitForExistence(timeout: 5))
    app.buttons["Two cameras"].tap()
    XCTAssertFalse(app.buttons["240 fps"].exists)
    XCTAssertTrue(app.buttons["60 fps"].exists)
    let live = app.switches["labLive"]
    app.buttons["30 fps"].tap()
    XCTAssertTrue(live.exists)
    XCTAssertFalse(live.isEnabled)
    app.buttons["60 fps"].tap()
    XCTAssertTrue(live.isEnabled)
    let image = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
    image.name = "Two cameras"
    image.lifetime = .keepAlways
    add(image)
    app.buttons["labApply"].tap()
    XCTAssertTrue(settings.waitForExistence(timeout: 5))
    XCTAssertTrue(settings.label.contains("60 fps"))
    settings.tap()
    app.buttons["Lead"].tap()
    XCTAssertTrue(app.descendants(matching: .any)["labLeadMain"].waitForExistence(timeout: 4))
    XCTAssertFalse(app.buttons["Two cameras"].exists)
    XCTAssertFalse(live.exists)
    app.buttons["labApply"].tap()
    XCTAssertTrue(settings.waitForExistence(timeout: 5))
    XCTAssertTrue(settings.label.contains("240 fps"))
    app.buttons["labTakes"].tap()
    XCTAssertTrue(app.navigationBars["Camera Lab takes"].waitForExistence(timeout: 6))
    app.buttons["Done"].firstMatch.tap()
    XCTAssertTrue(app.buttons["Close Camera Lab"].waitForExistence(timeout: 5))
    app.buttons["Close Camera Lab"].tap()
    XCTAssertTrue(app.buttons["morePlay"].waitForExistence(timeout: 6))
  }
}
#endif
