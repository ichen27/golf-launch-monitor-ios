import XCTest

#if targetEnvironment(simulator)
  final class MatScanUITests: XCTestCase {
    private func capture(_ name: String) {
      let image = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
      image.name = name
      image.lifetime = .keepAlways
      add(image)
    }

    private func openSessions(_ app: XCUIApplication) -> [String] {
      app.buttons["sessions"].tap()
      XCTAssertTrue(app.buttons["clips"].waitForExistence(timeout: 6))
      return app.buttons.matching(identifier: "sessionRow").allElementsBoundByIndex.map(\.label)
    }

    private func assertUncalibratedRange(_ app: XCUIApplication) {
      let guide = app.buttons["cameraGuide"]
      XCTAssertTrue(guide.waitForExistence(timeout: 8))
      XCTAssertEqual(guide.label, "Range setup")
      XCTAssertFalse(app.buttons["portraitQuickAim"].exists)
      XCTAssertFalse(app.buttons["startPortraitAuto"].exists)
      XCTAssertFalse(app.staticTexts["portraitWatchStatus"].exists)
      // Without the optional portrait kit, the equipment summary still shows the lens state.
      let equipment = app.buttons["portraitEquipment"]
      XCTAssertTrue(equipment.label.contains("Camera setup"), equipment.label)
      capture("Behind setup without a scan height")
    }

    func testOptionalBehindScanCanBeSkippedWithoutStartingRange() {
      continueAfterFailure = false
      let app = XCUIApplication()
      app.launchArguments += ["-Dimple.gameCamera", "swing", "-Dimple.behindLensFeet", "0"]
      app.launch()
      XCTAssertTrue(app.buttons["sessions"].waitForExistence(timeout: 12))
      let sessions = openSessions(app)
      app.buttons["play"].tap()
      XCTAssertTrue(app.buttons["range"].waitForExistence(timeout: 6))
      app.buttons["range"].tap()

      let behind = app.buttons["position.behind"]
      XCTAssertTrue(behind.waitForExistence(timeout: 6))
      let scan = app.switches.matching(identifier: "behindMatScan").firstMatch
      for position in ["position.trail", "position.lead"] {
        app.buttons[position].tap()
        XCTAssertTrue(app.buttons[position].isSelected)
        XCTAssertFalse(scan.exists)
      }
      behind.tap()
      XCTAssertTrue(scan.waitForExistence(timeout: 4))
      XCTAssertEqual(scan.value as? String, "0")
      scan.coordinate(withNormalizedOffset: CGVector(dx: 0.93, dy: 0.5)).tap()
      XCTAssertEqual(scan.value as? String, "1")
      capture("Optional Behind mat scan")
      app.buttons["setUpCamera"].tap()
      XCTAssertTrue(app.staticTexts["matScanUnavailable"].waitForExistence(timeout: 8))
      XCTAssertFalse(app.buttons["cameraGuide"].exists)
      capture("Scan unavailable on simulator")
      app.buttons["matScanSkip"].tap()
      assertUncalibratedRange(app)
      app.buttons["Done"].tap()
      XCTAssertTrue(app.buttons["sessions"].waitForExistence(timeout: 8))
      XCTAssertEqual(
        openSessions(app), sessions, "Skipping a scan must leave session scores unchanged.")
    }

    func testRescanFromComparisonCanStillSkipIntoSetup() {
      continueAfterFailure = false
      let app = XCUIApplication()
      app.launchArguments += [
        "-openFullSwing", "-matScanComparisonFixture", "-Dimple.behindLensFeet", "0",
      ]
      app.launch()
      let rescan = app.buttons["matScanAgain"]
      XCTAssertTrue(rescan.waitForExistence(timeout: 12))
      rescan.tap()
      XCTAssertTrue(app.staticTexts["matScanUnavailable"].waitForExistence(timeout: 8))
      app.buttons["matScanSkip"].tap()
      assertUncalibratedRange(app)
      XCTAssertFalse(rescan.exists)
    }

    func testMatScanComparisonCanRetryWithoutApplyingReferenceHeight() {
      continueAfterFailure = false
      let app = XCUIApplication()
      app.launchArguments += [
        "-openFullSwing", "-matScanComparisonFixture", "-Dimple.behindLensFeet", "0",
      ]
      app.launch()
      let frame = app.descendants(matching: .any)["matScanFrame"].firstMatch
      let result = app.staticTexts["matScanResult"]
      XCTAssertTrue(frame.waitForExistence(timeout: 12))
      capture("High-speed reference frame")
      func compare() {
        frame.coordinate(withNormalizedOffset: CGVector(dx: 0.40, dy: 0.72)).tap()
        XCTAssertFalse(result.exists)
        frame.coordinate(withNormalizedOffset: CGVector(dx: 0.54, dy: 0.60)).tap()
        XCTAssertTrue(result.waitForExistence(timeout: 4))
        XCTAssertTrue(result.label.contains("A ") && result.label.contains("B "), result.label)
        XCTAssertEqual(result.label.components(separatedBy: "px").count, 3, result.label)
      }
      compare()
      capture("Two landmark errors")
      app.buttons["matScanRetry"].tap()
      XCTAssertTrue(result.waitForNonExistence(timeout: 3))
      compare()
      let feet = app.textFields["matScanFeet"]
      feet.tap()
      feet.typeText("3.5")
      XCTAssertEqual(feet.value as? String, "3.5")
      XCTAssertEqual(app.staticTexts["matScanDelta"].label, "Scan minus measured height  -15.2 cm")
      let done = app.buttons["matScanKeyboardDone"]
      if done.exists && done.isHittable { done.tap() }
      capture("Temporary measured reference")
      app.buttons["matScanContinue"].tap()
      assertUncalibratedRange(app)
      if app.buttons["portraitEnterHeight"].exists {
        app.buttons["portraitEquipment"].tap()
        XCTAssertTrue(app.textFields["portraitLensFeet"].waitForExistence(timeout: 4))
        // The placeholder itself says 3.5. A valid entered height would enable the button.
        XCTAssertFalse(app.buttons["frameFullSwing"].isEnabled)
        capture("Equipment still requires measured height")
      }
    }
  }
#endif
