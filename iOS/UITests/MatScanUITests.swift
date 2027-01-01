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

    func testGuidedBallHeightOpensTargetAlignment() {
      continueAfterFailure = false
      let app = XCUIApplication()
      app.launchArguments += ["-legacyPlayFixture", "-Dimple.gameCamera", "swing", "-Dimple.behindLensFeet", "0", "-ballGuideFixture"]
      app.launch()
      XCTAssertTrue(app.buttons["range"].waitForExistence(timeout: 12))
      app.buttons["range"].tap()
      XCTAssertTrue(app.buttons["position.behind"].waitForExistence(timeout: 6))
      app.buttons["position.behind"].tap()
      app.buttons["setUpCamera"].tap()
      let start = app.buttons["calibrateBall"]
      let cancel = app.buttons["cancelBallCalibration"]
      XCTAssertTrue(cancel.waitForExistence(timeout: 5))
      capture("Ball placement")
      cancel.tap()
      XCTAssertTrue(start.waitForExistence(timeout: 6))
      start.tap()
      XCTAssertTrue(app.staticTexts["ballEstimatedHeight"].waitForExistence(timeout: 8))
      let confirm = app.buttons["confirmBallCalibration"]
      XCTAssertTrue(confirm.isEnabled && confirm.isHittable)
      capture("Ball height ready")
      confirm.tap()
      XCTAssertTrue(app.buttons["markPortraitAim"].waitForExistence(timeout: 6))
      XCTAssertFalse(app.buttons["startPortraitAuto"].exists)
      capture("Ball setup alignment")
    }

    func testBothSidePositionsDefaultToBallWithOptionalHeightMethods() {
      continueAfterFailure = false
      for position in ["trail", "lead"] {
        let app = XCUIApplication()
        app.launchArguments += ["-testImpactSetup", "-Dimple.gameCamera", "horizontal"]
        if position == "trail" {
          app.launchArguments += ["-legacyPlayFixture", "-ballGuideFixture"]
        } else {
          app.launchArguments += ["-Dimple.leadLensFeet", "0"]
        }
        app.launch()
        XCTAssertTrue(app.buttons["range"].waitForExistence(timeout: 12))
        app.buttons["range"].tap()
        if position == "trail" {
          let trail = app.buttons["position.trail"]
          XCTAssertTrue(trail.waitForExistence(timeout: 6))
          trail.tap()
        } else {
          XCTAssertTrue(app.staticTexts["leadNotice"].waitForExistence(timeout: 6))
          XCTAssertEqual(app.staticTexts["positionTitle"].label, "Lead horizontal")
          XCTAssertFalse(app.buttons["position.trail"].exists)
          XCTAssertFalse(app.buttons["position.behind"].exists)
          XCTAssertFalse(app.buttons["horizontalClose"].exists)
          capture("Lead horizontal setup")
        }
        let primary = app.buttons["setUpCamera"]
        XCTAssertEqual(primary.label, "Set up with ball")
        primary.tap()
        let options = app.buttons[position == "trail" ? "trailHeightOptions" : "impactHeightOptions"]
        XCTAssertTrue(options.waitForExistence(timeout: 10))
        let box = app.descendants(matching: .any)["sideBallTarget"]
        XCTAssertTrue(box.waitForExistence(timeout: 5))
        if position == "lead" {
          XCTAssertEqual(box.label, "Ball placement box")
          XCTAssertEqual(box.value as? String, "Waiting for ball")
          XCTAssertEqual(options.label, "Camera options")
          XCTAssertFalse(app.buttons["Align target manually"].exists)
          XCTAssertFalse(app.buttons["Enter height manually"].exists)
        }
        XCTAssertFalse(app.staticTexts["Scanning ground"].exists)
        capture(position + " automatic ball placement")
        options.tap()
        XCTAssertTrue(app.buttons["Use stereo"].waitForExistence(timeout: 5))
        if position == "lead" {
          XCTAssertTrue(app.buttons["Scan mat with AR"].exists)
          XCTAssertTrue(app.buttons["Align target manually"].exists)
          XCTAssertTrue(app.buttons["Ball and club settings"].exists)
          XCTAssertTrue(app.buttons["Enter height manually"].exists)
        }
        capture(position + " alternate heights")
        if position == "lead" {
          app.buttons["Enter height manually"].tap()
          XCTAssertTrue(app.alerts["Camera height"].waitForExistence(timeout: 5))
          XCTAssertFalse(app.alerts.buttons["Set height"].isEnabled)
        }
        app.terminate()
      }
    }

    func testOptionalBehindScanCanBeSkippedWithoutStartingRange() {
      continueAfterFailure = false
      let app = XCUIApplication()
      app.launchArguments += ["-legacyPlayFixture", "-Dimple.gameCamera", "swing", "-Dimple.behindLensFeet", "0"]
      app.launch()
      XCTAssertTrue(app.buttons["sessions"].waitForExistence(timeout: 12))
      let sessions = openSessions(app)
      app.buttons["play"].tap()
      XCTAssertTrue(app.buttons["range"].waitForExistence(timeout: 6))
      app.buttons["range"].tap()

      let behind = app.buttons["position.behind"]
      XCTAssertTrue(behind.waitForExistence(timeout: 6))
      let scan = app.buttons["scanGround"]
      for position in ["position.trail", "position.lead"] {
        app.buttons[position].tap()
        XCTAssertTrue(app.buttons[position].isSelected)
        XCTAssertTrue(scan.isHittable)
        XCTAssertTrue(app.buttons["setUpCamera"].isHittable)
      }
      behind.tap()
      XCTAssertTrue(scan.waitForExistence(timeout: 4))
      XCTAssertTrue(scan.isHittable)
      capture("Optional Behind mat scan")
      scan.tap()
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

    func testOneSurfaceOpensTheSelectedCameraWithoutASecondMark() {
      continueAfterFailure = false
      let app = XCUIApplication()
      app.launchArguments += [
        "-legacyPlayFixture", "-Dimple.gameCamera", "swing", "-Dimple.behindLensFeet", "0", "-matScanGuideFixture",
        "-testImpactSetup",
      ]
      for position in ["behind", "lead", "trail"] {
        app.launch()
        XCTAssertTrue(app.buttons["range"].waitForExistence(timeout: 12))
        app.buttons["range"].tap()
        let option = app.buttons["position.\(position)"]
        XCTAssertTrue(option.waitForExistence(timeout: 6))
        option.tap()
        app.buttons["scanGround"].tap()
        let mark = app.buttons["matScanSurface"]
        XCTAssertTrue(mark.waitForExistence(timeout: 8))
        capture("\(position) ground guide")
        mark.tap()
        let next = app.buttons["matScanCompare"]
        XCTAssertTrue(next.waitForExistence(timeout: 4))
        XCTAssertEqual(next.label, "Continue to camera")
        XCTAssertEqual(app.buttons["matScanAddMark"].exists, position == "behind")
        XCTAssertTrue(next.isHittable && next.isEnabled)
        next.tap()
        if position == "behind" {
          assertUncalibratedRange(app)
          XCTAssertFalse(app.buttons["matScanAgain"].exists)
        } else {
          let camera = app.buttons[position == "lead" ? "returnToSwing" : "primary"]
          XCTAssertTrue(camera.waitForExistence(timeout: 15))
        }
        app.terminate()
      }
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
