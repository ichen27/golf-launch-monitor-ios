import XCTest

final class RecorderTests: XCTestCase {
  private func capture(_ name: String) {
    let image = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
    image.name = name
    image.lifetime = .keepAlways
    add(image)
  }

  private func openGame(_ id: String, in app: XCUIApplication, reviewOptions: Bool = false) {
    let game = app.buttons[id]
    XCTAssertTrue(game.waitForExistence(timeout: 12), id)
    game.tap()
    if id == "course" {
      let pebble = app.buttons["course.pebble"]
      XCTAssertTrue(pebble.waitForExistence(timeout: 5))
      pebble.tap()
      if !reviewOptions {
        let next = app.buttons["choosePosition"]
        XCTAssertTrue(next.waitForExistence(timeout: 5))
        next.tap()
      }
    }
  }

  private func openLabChooser(_ app: XCUIApplication) {
    let menu = app.buttons["morePlay"]
    XCTAssertTrue(menu.waitForExistence(timeout: 8))
    menu.tap()
    XCTAssertTrue(app.buttons["arcLab"].waitForExistence(timeout: 4))
    app.buttons["arcLab"].tap()
  }

  #if targetEnvironment(simulator)
    // Exercise the same embedded player as Behind games without requiring a
    // private camera model or a swing fixture. A warm landscape player can
    // mask a startup crash when UIKit checks the hidden Unity window.
    func testColdPortraitPlayerStartup() {
      let app = XCUIApplication()
      app.launchArguments.append("-openShotLab")
      app.launch()
      let play = app.webViews.firstMatch.buttons["Play shot"]
      XCTAssertTrue(play.waitForExistence(timeout: 30))
      XCTAssertLessThan(app.frame.width, app.frame.height)
      app.buttons["closeLab"].tap()
      XCTAssertTrue(app.buttons["range"].waitForExistence(timeout: 10))
      XCTAssertLessThan(app.frame.width, app.frame.height)
    }

    func testHandsFreeOptionsFollowCameraChanges() {
      let app = XCUIApplication()
      app.launchArguments.append("-legacyPlayFixture")
      app.launchArguments += ["-Dimple.gameCamera", "swing", "-Dimple.commands", "NO"]
      app.launch()
      let control = app.buttons["handsFree"]
      func toggle(_ id: String, _ label: String) {
        XCTAssertTrue(control.waitForExistence(timeout: 12))
        control.tap()
        let item = app.descendants(matching: .any).matching(
          NSPredicate(format: "identifier == %@ OR label == %@", id, label)
        ).firstMatch
        XCTAssertTrue(item.waitForExistence(timeout: 5))
        item.tap()
        if !item.waitForNonExistence(timeout: 2) {
          app.coordinate(withNormalizedOffset: CGVector(dx: 0.05, dy: 0.6)).tap()
        }
      }
      XCTAssertTrue(app.buttons["range"].waitForExistence(timeout: 15))
      app.buttons["range"].tap()
      XCTAssertTrue(app.buttons["position.behind"].waitForExistence(timeout: 6))
      app.buttons["position.behind"].tap()
      app.buttons["setUpCamera"].tap()
      XCTAssertTrue(control.waitForExistence(timeout: 10))
      let before = control.value as? String ?? ""
      toggle("speakShots", "Speak shot results")
      XCTAssertNotEqual((control.value as? String ?? "").contains("Spoken results"),
        before.contains("Spoken results"))
      toggle("scanClubs", "Detect club markings")
      let changed = control.value as? String ?? ""
      XCTAssertNotEqual(changed.contains("Club detection"), before.contains("Club detection"))
      capture("Hands-free Behind")
      app.buttons["Done"].tap()
      XCTAssertTrue(app.buttons["range"].waitForExistence(timeout: 8))
      app.buttons["shotLabMode"].tap()
      app.buttons["position.lead"].tap()
      app.buttons["setUpCamera"].tap()
      XCTAssertTrue(control.waitForExistence(timeout: 10))
      XCTAssertEqual(control.value as? String ?? "", changed)
      capture("Hands-free Lead")
      app.buttons["returnToSwing"].tap()
      XCTAssertTrue(app.buttons["position.trail"].waitForExistence(timeout: 8))
      app.buttons["position.trail"].tap()
      app.buttons["setUpCamera"].tap()
      XCTAssertTrue(app.buttons["primary"].waitForExistence(timeout: 12))
      XCTAssertTrue(control.waitForExistence(timeout: 6))
      XCTAssertEqual(control.value as? String ?? "", changed)
      toggle("scanClubs", "Detect club markings")
      toggle("speakShots", "Speak shot results")
      XCTAssertEqual(control.value as? String ?? "", before)
      capture("Hands-free Trail")
    }

    func testLeadOnlyPlayIgnoresSavedMounts() {
      continueAfterFailure = false
      for (game, previous) in [("range", "swing"), ("closest", "horizontal"),
                               ("course", "closeTrail"), ("shotLabMode", "swing")] {
        let app = XCUIApplication()
        app.launchArguments += ["-Dimple.gameCamera", previous, "-testImpactSetup"]
        app.launch()
        openGame(game, in: app)
        let guide = app.staticTexts["leadNotice"]
        XCTAssertTrue(guide.waitForExistence(timeout: 6))
        XCTAssertTrue(guide.label.contains("1× Main"))
        XCTAssertEqual(app.staticTexts["positionTitle"].label, "Lead horizontal")
        for id in ["position.behind", "position.trail", "horizontalGuide", "horizontalClose", "scanGround"] {
          XCTAssertFalse(app.buttons[id].exists)
        }
        let setup = app.buttons["setUpCamera"]
        XCTAssertEqual(setup.label, "Set up with ball")
        setup.tap()
        let boxes = app.descendants(matching: .any).matching(identifier: "sideBallTarget")
        XCTAssertTrue(boxes.firstMatch.waitForExistence(timeout: 10), game)
        XCTAssertEqual(boxes.count, 1, game)
        XCTAssertEqual(app.staticTexts["strikeGuidance"].label, "Place the ball in the box", game)
        XCTAssertTrue(app.buttons["impactHeightOptions"].exists)
        XCTAssertFalse(app.descendants(matching: .any)["leadSetupProgress"].exists)
        XCTAssertFalse(app.segmentedControls["strikeBall"].exists)
        for id in ["impactLensHeight", "impactClub", "strikeAim", "startImpact"] {
          XCTAssertFalse(app.buttons[id].exists, "\(game) unexpectedly shows \(id)")
        }
        capture("\(game) waiting for a ball")
        let back = app.buttons["returnToSwing"]
        XCTAssertTrue(back.waitForExistence(timeout: 10))
        back.tap()
        XCTAssertTrue(guide.waitForExistence(timeout: 8))
        XCTAssertTrue(boxes.firstMatch.waitForNonExistence(timeout: 5))
        XCTAssertFalse(app.buttons["position.trail"].exists)
        app.terminate()
      }
    }

    func testPositionDiagramSwitchesBeforeStarting() {
      let app = XCUIApplication()
      app.launchArguments.append("-legacyPlayFixture")
      app.launchArguments += ["-Dimple.gameCamera", "swing"]
      app.launch()
      XCTAssertTrue(app.buttons["range"].waitForExistence(timeout: 10))
      app.buttons["range"].tap()
      let behind = app.buttons["position.behind"]
      let trail = app.buttons["position.trail"]
      let lead = app.buttons["position.lead"]
      XCTAssertTrue(behind.waitForExistence(timeout: 5))
      XCTAssertTrue(behind.isSelected)
      XCTAssertTrue(app.staticTexts["Position"].exists)
      XCTAssertLessThan(lead.frame.midY, trail.frame.midY)
      XCTAssertLessThan(trail.frame.midY, behind.frame.midY)
      XCTAssertLessThan(behind.frame.midX, trail.frame.midX)
      // Tap the dots directly. The navigation tests also tap their labels.
      for (button, x) in [(trail, 0.2), (lead, 0.2), (behind, 0.76)] {
        XCTAssertTrue(button.isHittable)
        XCTAssertGreaterThanOrEqual(button.frame.height, 44)
        button.coordinate(withNormalizedOffset: CGVector(dx: x, dy: 0.5)).tap()
        XCTAssertTrue(button.isSelected)
        XCTAssertEqual(app.staticTexts["positionTitle"].label, button.label)
        XCTAssertEqual(app.buttons["horizontalGuide"].exists, trail.isSelected)
        XCTAssertEqual(app.staticTexts["leadNotice"].exists, lead.isSelected)
        XCTAssertTrue(app.buttons["shotDelay"].exists)
        XCTAssertFalse(app.buttons["cameraGuide"].exists)
        capture("Range " + button.label)
      }
    }

    func testCameraChoiceAndCancellationAcrossGames() {
      let app = XCUIApplication()
      app.launchArguments.append("-legacyPlayFixture")
      app.launch()
      // The first control can appear before UIKit finishes rotating the window.
      // Inspect both dimensions in one snapshot during each poll.
      func checkRotation(landscape: Bool) {
        let oriented = NSPredicate { _, _ in
          let frame = app.frame
          return landscape ? frame.width > frame.height : frame.height > frame.width
        }
        let ready = XCTNSPredicateExpectation(predicate: oriented, object: app)
        XCTAssertEqual(XCTWaiter.wait(for: [ready], timeout: 5), .completed)
      }
      for game in ["range", "course", "closest", "shotLabMode"] {
        openGame(game, in: app)
        let trail = app.buttons["position.trail"]
        XCTAssertTrue(trail.waitForExistence(timeout: 5))
        XCTAssertTrue(app.buttons["position.lead"].exists)
        if game == "range" { trail.tap() }
        XCTAssertTrue(trail.isSelected)
        XCTAssertTrue(app.buttons["horizontalGuide"].exists)
        XCTAssertTrue(app.buttons["horizontalClose"].exists)
        capture("Camera options " + game)
        if game == "range" {
          app.buttons["horizontalGuide"].tap()
          let guide = app.segmentedControls["comparePositions"]
          XCTAssertTrue(guide.waitForExistence(timeout: 5))
          guide.buttons["Closer"].tap()
          XCTAssertTrue(guide.buttons["Closer"].isSelected)
          capture("Closer horizontal mount")
          app.buttons["closeSetup"].firstMatch.tap()
          XCTAssertTrue(guide.waitForNonExistence(timeout: 5))
        }
        app.buttons["setUpCamera"].tap()
        XCTAssertTrue(app.buttons["primary"].waitForExistence(timeout: 10))
        checkRotation(landscape: true)
        app.buttons["exitGame"].tap()
        XCTAssertTrue(app.buttons["range"].waitForExistence(timeout: 8))
        checkRotation(landscape: false)
      }
      app.buttons["closest"].tap()
      app.buttons["position.behind"].tap()
      app.buttons["setUpCamera"].tap()
      XCTAssertTrue(app.buttons["cameraGuide"].waitForExistence(timeout: 8))
      checkRotation(landscape: false)
      app.buttons["Done"].tap()
    }

    func testImpactSetupsReturnToTheSelectedCourseOrPinChallenge() {
      for (game, title) in [("course", "Course"), ("closest", "Closest to the Pin")] {
        let app = XCUIApplication()
        app.launchArguments.append("-legacyPlayFixture")
        app.launch()
        openGame(game, in: app)
        let lead = app.buttons["position.lead"]
        XCTAssertTrue(lead.waitForExistence(timeout: 5))
        lead.tap()
        app.buttons["setUpCamera"].tap()
        let leadBack = app.buttons["returnToSwing"]
        XCTAssertTrue(leadBack.waitForExistence(timeout: 8))
        XCTAssertEqual(leadBack.label, title)
        leadBack.tap()
        XCTAssertTrue(lead.waitForExistence(timeout: 8))
        XCTAssertTrue(lead.isSelected)

        let trail = app.buttons["position.trail"]
        trail.tap()
        let mount = app.buttons["horizontalClose"]
        XCTAssertTrue(mount.waitForExistence(timeout: 5))
        if !mount.isHittable { app.swipeUp() }
        mount.tap()
        let driver = app.buttons["closeDriver"]
        XCTAssertTrue(driver.waitForExistence(timeout: 5))
        driver.tap()
        let trailBack = app.buttons["returnToHorizontal"]
        XCTAssertTrue(trailBack.waitForExistence(timeout: 8))
        XCTAssertEqual(trailBack.label, title)
        trailBack.tap()
        XCTAssertTrue(trail.waitForExistence(timeout: 8))
        XCTAssertTrue(trail.isSelected)
        XCTAssertTrue(app.buttons[game == "course" ? "closeSetup" : "targetYards"].exists)
        app.terminate()
      }
    }

    func testHorizontalCourseAndPin() throws {
      for game in ["course", "closest"] {
        let app = XCUIApplication()
        app.launchArguments.append("-legacyPlayFixture")
        app.launchArguments += ["-SwingScope.shotDisplayDelay", "0"]
        app.launch()
        openGame(game, in: app)
        app.buttons["position.trail"].tap()
        app.buttons["setUpCamera"].tap()
        XCTAssertTrue(app.buttons["primary"].waitForExistence(timeout: 10))
        if app.staticTexts["Capture only · Example scoring retired"].exists || app.staticTexts["Capture only · 3D detector unavailable"].exists {
          throw XCTSkip("Requires the local camera model.")
        }
        app.buttons["primary"].tap()
        let web = app.webViews.firstMatch
        let result = game == "course" ? web.buttons["Mulligan"] : app.buttons["nextExample"]
        XCTAssertTrue(result.waitForExistence(timeout: 70), game)
        XCTAssertFalse(web.buttons["Hit shot"].exists)
        capture("Horizontal result " + game)
        app.terminate()
      }
    }

    func testHorizontalSessionKeepsCameraOnResume() throws {
      let app = XCUIApplication()
      app.launchArguments.append("-legacyPlayFixture")
      app.launchArguments += ["-SwingScope.shotDisplayDelay", "0"]
      app.launch()
      XCTAssertTrue(app.buttons["range"].waitForExistence(timeout: 10))
      app.buttons["range"].tap()
      app.buttons["position.trail"].tap()
      app.buttons["setUpCamera"].tap()
      XCTAssertTrue(app.buttons["primary"].waitForExistence(timeout: 8))
      if app.staticTexts["Capture only · Example scoring retired"].exists || app.staticTexts["Capture only · 3D detector unavailable"].exists {
        throw XCTSkip("Requires the local camera model.")
      }
      capture("Horizontal alignment")
      app.buttons["primary"].tap()
      XCTAssertTrue(app.buttons["nextExample"].waitForExistence(timeout: 55))
      capture("Horizontal range")
      app.buttons["roundMenu"].tap()
      app.buttons["Save & exit"].tap()
      XCTAssertTrue(app.buttons["resumeLast"].waitForExistence(timeout: 8))
      app.buttons["closest"].tap()
      app.buttons["position.behind"].tap()
      app.buttons["setUpCamera"].tap()
      XCTAssertTrue(app.buttons["cameraGuide"].waitForExistence(timeout: 8))
      app.buttons["Done"].tap()
      app.buttons["resumeLast"].tap()
      XCTAssertTrue(app.buttons["primary"].waitForExistence(timeout: 8))
      XCTAssertGreaterThan(app.frame.width, app.frame.height)
      app.buttons["exitGame"].tap()
      app.buttons["sessions"].tap()
      let row = app.buttons.matching(identifier: "sessionRow").firstMatch
      XCTAssertTrue(row.waitForExistence(timeout: 6))
      XCTAssertTrue(row.label.contains("Trail-side close-up"))
      capture("Saved camera choices")
      row.tap()
      XCTAssertTrue(app.staticTexts["sessionCamera"].waitForExistence(timeout: 6))
      XCTAssertTrue(app.staticTexts["sessionCamera"].label.contains("Trail-side close-up"))
      app.buttons["resumeSession"].tap()
      XCTAssertTrue(app.buttons["primary"].waitForExistence(timeout: 8))
    }

    func testShotLabImpactSetupAndSavedImpacts() {
      let app = XCUIApplication()
      app.launchArguments.append("-legacyPlayFixture")
      app.launch()
      XCTAssertTrue(app.buttons["shotLabMode"].waitForExistence(timeout: 10))
      app.buttons["shotLabMode"].tap()
      XCTAssertTrue(app.buttons["position.lead"].waitForExistence(timeout: 5))
      app.buttons["position.lead"].tap()
      app.buttons["setUpCamera"].tap()
      // With no live camera, the unavailable device must offer recovery.
      XCTAssertTrue(app.buttons["Retry camera"].waitForExistence(timeout: 8))
      XCTAssertFalse(app.buttons["startImpact"].exists)
      XCTAssertTrue(app.buttons["impactEquipment"].exists)
      XCTAssertTrue(app.switches["impactAutosave"].exists)
      let leadBack = app.buttons["returnToSwing"]
      XCTAssertEqual(leadBack.label, "Shot Lab")
      capture("Shot Lab impact setup")
      leadBack.tap()
      let trail = app.buttons["position.trail"]
      XCTAssertTrue(trail.waitForExistence(timeout: 8))
      XCTAssertTrue(app.staticTexts["Shot Lab"].exists)
      trail.tap()
      app.buttons["horizontalClose"].tap()
      XCTAssertTrue(app.buttons["closeIron"].waitForExistence(timeout: 5))
      XCTAssertEqual(app.buttons["closeBackToRange"].label, "Shot Lab")
      app.buttons["closeIron"].tap()
      let trailBack = app.buttons["returnToHorizontal"]
      XCTAssertTrue(trailBack.waitForExistence(timeout: 8))
      XCTAssertEqual(trailBack.label, "Shot Lab")
      trailBack.tap()
      XCTAssertTrue(trail.waitForExistence(timeout: 8))
      XCTAssertTrue(trail.isSelected)
      XCTAssertTrue(app.staticTexts["Shot Lab"].exists)
      app.buttons["closeSetup"].tap()
      XCTAssertTrue(app.buttons["sessions"].waitForExistence(timeout: 8))
      app.buttons["sessions"].tap()
      XCTAssertTrue(app.buttons["impactHistory"].waitForExistence(timeout: 5))
      app.buttons["impactHistory"].tap()
      XCTAssertTrue(app.navigationBars["Saved impacts"].waitForExistence(timeout: 5))
      capture("Saved impact library")
    }

    func testStrikeOpensFromRangeAndPreservesLeadSelection() {
      let app = XCUIApplication()
      app.launchArguments += ["-testImpactSetup", "-Dimple.leadLensFeet", "5"]
      app.launch()
      XCTAssertTrue(app.buttons["range"].waitForExistence(timeout: 10))
      app.buttons["range"].tap()
      let lead = app.staticTexts["leadNotice"]
      XCTAssertTrue(lead.waitForExistence(timeout: 5))
      XCTAssertTrue(lead.label.contains("1× Main"))
      XCTAssertFalse(app.buttons["position.behind"].exists)
      XCTAssertFalse(app.buttons["position.trail"].exists)
      XCTAssertTrue(app.buttons["shotDelay"].exists)
      capture("Lead side")
      app.buttons["setUpCamera"].tap()
      let back = app.buttons["returnToSwing"]
      XCTAssertTrue(back.waitForExistence(timeout: 5))
      XCTAssertEqual(back.label, "Range")
      openGame("impactHeightOptions", in: app)
      openGame("Use manual height (5 ft)", in: app)
      XCTAssertTrue(app.buttons["impactLensHeight"].waitForExistence(timeout: 5))
      let ball = app.segmentedControls["strikeBall"]
      XCTAssertTrue(ball.waitForExistence(timeout: 4))
      ball.buttons["Foam"].tap()
      XCTAssertTrue(ball.buttons["Foam"].isSelected)
      let aim = app.buttons["strikeAim"]
      aim.tap()
      XCTAssertEqual(aim.label, "Cancel alignment")
      aim.tap()
      XCTAssertEqual(aim.label, "Align target")
      capture("Lead setup and foam check")
      ball.buttons["Regulation"].tap()
      back.tap()
      XCTAssertTrue(lead.waitForExistence(timeout: 5))
      XCTAssertEqual(app.staticTexts["positionTitle"].label, "Lead horizontal")
      XCTAssertFalse(app.buttons["position.behind"].exists)
      XCTAssertTrue(app.buttons["shotDelay"].exists)
      capture("Back to Lead placement")
    }

    func testHorizontalCloseChoosesClubWithoutChangingGameCamera() {
      let app = XCUIApplication()
      app.launchArguments.append("-legacyPlayFixture")
      app.launchArguments += ["-Dimple.gameCamera", "swing"]
      app.launch()
      XCTAssertTrue(app.buttons["range"].waitForExistence(timeout: 10))
      let resume = app.buttons["resumeLast"]
      let previous = resume.exists ? resume.value as? String : nil
      app.buttons["range"].tap()
      let chooser = app.buttons["position.trail"]
      XCTAssertTrue(chooser.waitForExistence(timeout: 5))
      chooser.tap()
      for (choice, club) in [("closeDriver", "Driver"), ("closeIron", "7 iron")] {
        XCTAssertTrue(app.buttons["horizontalClose"].waitForExistence(timeout: 5))
        if club == "Driver" { capture("Trail side options") }
        app.buttons["horizontalClose"].tap()
        XCTAssertTrue(app.buttons[choice].waitForExistence(timeout: 5))
        XCTAssertFalse(app.buttons["setUpCamera"].exists)
        XCTAssertFalse(app.staticTexts["strikeGuidance"].exists)
        capture("Horizontal Close placement")
        app.buttons[choice].tap()
        let back = app.buttons["returnToHorizontal"]
        XCTAssertTrue(back.waitForExistence(timeout: 8))
        XCTAssertEqual(back.label, "Range")
        XCTAssertEqual(app.buttons["impactClub"].value as? String, club)
        XCTAssertFalse(app.buttons["strikeDirection"].exists)
        XCTAssertFalse(app.switches["Asymmetric dots"].exists)
        XCTAssertFalse(app.buttons["primary"].exists)
        capture("Impact " + club)
        back.tap()
        XCTAssertTrue(chooser.waitForExistence(timeout: 6))
        XCTAssertTrue(chooser.isSelected)
      }
      app.buttons["closeSetup"].tap()
      XCTAssertTrue(chooser.waitForNonExistence(timeout: 5))
      XCTAssertEqual(resume.exists ? resume.value as? String : nil, previous)
      app.buttons["range"].tap()
      XCTAssertTrue(chooser.waitForExistence(timeout: 5))
      XCTAssertTrue(app.buttons["position.behind"].isSelected)
    }

    func testPortraitAutoSetup() throws {
      let app = XCUIApplication()
      app.launchArguments.append("-legacyPlayFixture")
      app.launchArguments += ["-Dimple.gameCamera", "swing", "-Dimple.behindLensFeet", "0"]
      app.launch()
      let entry = app.buttons["range"]
      XCTAssertTrue(entry.waitForExistence(timeout: 10))
      XCTAssertLessThan(app.frame.width, app.frame.height)
      capture("Portrait home")
      entry.tap()
      XCTAssertTrue(app.buttons["setUpCamera"].waitForExistence(timeout: 6))
      XCTAssertTrue(app.buttons["shotDelay"].exists)
      XCTAssertFalse(app.buttons["cameraGuide"].exists)
      app.buttons["setUpCamera"].tap()
      XCTAssertTrue(app.buttons["cameraGuide"].waitForExistence(timeout: 6))
      XCTAssertEqual(app.buttons["cameraGuide"].label, "Range setup")
      XCTAssertTrue(app.buttons["portraitEquipment"].exists)
      XCTAssertFalse(app.buttons["frameFullSwing"].exists)
      XCTAssertFalse(app.buttons["portraitMode"].exists)
      XCTAssertFalse(app.segmentedControls.buttons["Angled · Landscape"].exists)
      capture("Range setup")
      let enterHeight = app.buttons["portraitEnterHeight"]
      guard enterHeight.waitForExistence(timeout: 3) else {
        throw XCTSkip("Optional portrait model assets required.")
      }
      XCTAssertFalse(app.buttons["portraitQuickAim"].exists)
      enterHeight.tap()
      let frame = app.buttons["frameFullSwing"]
      XCTAssertTrue(frame.waitForExistence(timeout: 5))
      let feet = app.textFields["portraitLensFeet"]
      XCTAssertTrue(feet.waitForExistence(timeout: 3))
      XCTAssertFalse(frame.isEnabled)
      feet.tap()
      feet.typeText("3.5")
      XCTAssertTrue(frame.isEnabled)
      frame.tap()
      XCTAssertTrue(app.buttons["portraitQuickAim"].waitForExistence(timeout: 4))
      app.buttons["portraitEquipment"].tap()
      XCTAssertTrue(feet.waitForExistence(timeout: 3))
      XCTAssertEqual(feet.value as? String, "3.5")
      let foam = app.buttons["portraitFoam"]
      XCTAssertFalse(app.segmentedControls["portraitFraming"].exists)
      XCTAssertFalse(app.buttons["portraitSetupClub"].exists)
      XCTAssertFalse(app.steppers["portraitTeeHeight"].exists)
      XCTAssertFalse(app.segmentedControls.buttons["Two marks"].exists)
      app.buttons["portraitRegulation"].tap()
      XCTAssertTrue(app.buttons["portraitRegulation"].isSelected)
      capture("Regulation setup")
      foam.tap()
      XCTAssertTrue(foam.isSelected)
      capture("Foam setup")
      frame.tap()
      let align = app.buttons["portraitQuickAim"]
      XCTAssertTrue(align.waitForExistence(timeout: 4))
      XCTAssertEqual(align.label, "Align target")
      XCTAssertFalse(align.isEnabled, "No live camera on the simulator.")
      XCTAssertFalse(app.buttons["startPortraitAuto"].exists)
      capture("Portrait camera controls")
      app.buttons["cameraOptions"].tap()
      XCTAssertTrue(app.buttons["recordFullSwing"].waitForExistence(timeout: 3))
    }

    private func waitForPortraitRead(
      _ app: XCUIApplication, count: Int = 1, timeout: TimeInterval = 75
    ) {
      let status = app.staticTexts["portraitWatchStatus"]
      let expected = "Auto · \(count) saved · \(count) read"
      let read = expectation(for: NSPredicate(format: "value == %@", expected), evaluatedWith: status)
      wait(for: [read], timeout: timeout)
      let idle = expectation(
        for: NSPredicate(format: "enabled == true"), evaluatedWith: app.buttons["portraitViews"])
      wait(for: [idle], timeout: 35)
    }

    private func exitPortraitGame(_ app: XCUIApplication, finish: Bool = true) {
      app.buttons["portraitSessionMenu"].tap()
      let resume = app.buttons["resumePlay"]
      XCTAssertTrue(resume.waitForExistence(timeout: 5))
      capture("Paused session")
      resume.tap()
      XCTAssertTrue(resume.waitForNonExistence(timeout: 5))
      app.buttons["portraitSessionMenu"].tap()
      XCTAssertTrue(resume.waitForExistence(timeout: 5))
      if finish {
        app.buttons["End session"].tap()
        let confirm = app.sheets["End this session?"].buttons["End session"]
        XCTAssertTrue(confirm.waitForExistence(timeout: 4))
        confirm.tap()
      } else {
        app.buttons["Save and exit"].tap()
      }
      XCTAssertTrue(app.buttons["range"].waitForExistence(timeout: 8))
    }

    func testCourseSelectionBeforeRoundSetup() {
      let app = XCUIApplication()
      app.launch()
      let course = app.buttons["course"]
      XCTAssertTrue(course.waitForExistence(timeout: 10))
      course.tap()
      let pebble = app.buttons["course.pebble"]
      guard pebble.waitForExistence(timeout: 5) else {
        return XCTFail("Play a Course must offer Pebble Beach before round setup")
      }
      XCTAssertTrue(pebble.label.contains("Pebble Beach"))
      XCTAssertFalse(app.buttons["setUpCamera"].exists)
      capture("Course selection")
      pebble.tap()
      XCTAssertTrue(app.buttons["roundHoles"].waitForExistence(timeout: 5))
      let next = app.buttons["choosePosition"]
      XCTAssertTrue(next.exists)
      next.tap()
      XCTAssertTrue(app.buttons["setUpCamera"].waitForExistence(timeout: 5))
      app.buttons["closeSetup"].tap()
      XCTAssertTrue(next.waitForExistence(timeout: 5))
      app.buttons["closeSetup"].tap()
      XCTAssertTrue(pebble.waitForExistence(timeout: 5))
      app.buttons["closeSetup"].tap()
      XCTAssertTrue(pebble.waitForNonExistence(timeout: 5))
      XCTAssertTrue(course.isHittable)
      course.tap()
      XCTAssertTrue(pebble.waitForExistence(timeout: 5))
    }

    func testPortraitHomeRoutes() throws {
      let app = XCUIApplication()
      app.launchArguments.append("-legacyPlayFixture")
      app.launchArguments += ["-Dimple.gameCamera", "swing"]
      app.launch()
      XCTAssertTrue(app.buttons["range"].waitForExistence(timeout: 10))
      XCTAssertFalse(app.buttons["shotLab"].exists)
      XCTAssertFalse(app.buttons["tourRange"].exists)
      for id in ["morePlay", "range", "course", "closest", "shotLabMode", "play", "sessions"] {
        let button = app.buttons[id]
        XCTAssertTrue(button.isHittable, id)
        XCTAssertGreaterThanOrEqual(button.frame.height, 44, id)
      }
      capture("Dimple Play")
      for (id, title) in [("course", "Play a Course"), ("closest", "Closest to the Pin"),
                          ("fullSwing", "Capture only"), ("clips", "Clips")] {
        if id == "fullSwing" { app.buttons["morePlay"].tap() }
        if id == "clips" { app.buttons["sessions"].tap() }
        openGame(id, in: app, reviewOptions: true)
        if id == "fullSwing" { openGame("setUpCamera", in: app) }
        if id == "course" || id == "closest" {
          XCTAssertTrue(app.buttons[id == "course" ? "choosePosition" : "setUpCamera"].waitForExistence(timeout: 6))
          XCTAssertFalse(app.buttons["cameraGuide"].exists)
          XCTAssertEqual(app.buttons["roundHoles"].exists, id == "course")
          XCTAssertEqual(app.buttons["roundMulligans"].exists, id == "course")
          XCTAssertEqual(app.buttons["targetYards"].exists, id == "closest")
          capture("Options " + title)
          if id == "course" {
            app.buttons["previewHoles"].tap()
            XCTAssertTrue(app.buttons["Next hole"].waitForExistence(timeout: 5))
            app.buttons["Next hole"].tap()
            capture("Hole preview")
            app.buttons["Done"].tap()
            app.buttons["choosePosition"].tap()
          }
          app.buttons["setUpCamera"].tap()
        }
        let guide = app.buttons["cameraGuide"]
        XCTAssertTrue(guide.waitForExistence(timeout: 8))
        XCTAssertEqual(guide.label, id == "clips" ? title : title + " setup")
        XCTAssertLessThan(app.frame.width, app.frame.height)
        if id == "clips" {
          XCTAssertTrue(app.buttons["cameraClips"].exists)
        } else {
          XCTAssertFalse(app.buttons["frameFullSwing"].exists)
          XCTAssertFalse(app.segmentedControls.buttons["Side · Portrait"].exists)
        }
        capture("Portrait " + title)
        app.buttons["Done"].tap()
      }
      XCTAssertTrue(app.navigationBars["Sessions"].waitForExistence(timeout: 6))
      XCTAssertLessThan(app.frame.width, app.frame.height)
      capture("Portrait sessions")
      app.buttons["play"].tap()
      XCTAssertTrue(app.buttons["range"].waitForExistence(timeout: 5))
    }

    func testPreflightCancellation() throws {
      let app = XCUIApplication()
      app.launch()
      XCTAssertTrue(app.buttons["range"].waitForExistence(timeout: 10))
      let before = app.buttons["resumeLast"].exists
      app.buttons["range"].tap()
      XCTAssertTrue(app.buttons["shotDelay"].waitForExistence(timeout: 5))
      XCTAssertFalse(app.buttons["roundHoles"].exists)
      XCTAssertFalse(app.buttons["targetYards"].exists)
      capture("Range delay")
      app.buttons["closeSetup"].tap()
      XCTAssertTrue(app.buttons["setUpCamera"].waitForNonExistence(timeout: 5))
      let resume = app.buttons["resumeLast"]
      XCTAssertEqual(before, resume.exists)
      XCTAssertFalse(app.buttons["cameraGuide"].exists)
      if before {
        XCTAssertTrue(resume.label.contains("Lead"))
        resume.tap()
        let setup = app.buttons["returnToSwing"]
        XCTAssertTrue(setup.waitForExistence(timeout: 8))
        XCTAssertFalse(app.buttons["setUpCamera"].exists)
        setup.tap()
        XCTAssertTrue(resume.waitForExistence(timeout: 8))
      }
    }

    func testPortraitTools() throws {
      let app = XCUIApplication()
      app.launch()
      openLabChooser(app)
      XCTAssertTrue(app.buttons["shotLab"].waitForExistence(timeout: 10))
      app.buttons["shotLab"].tap()
      XCTAssertTrue(app.buttons["switchPhysicsLab"].waitForExistence(timeout: 10))
      XCTAssertTrue(app.webViews.firstMatch.buttons["Play shot"].waitForExistence(timeout: 30))
      XCTAssertLessThan(app.frame.width, app.frame.height)
      capture("Portrait shot lab")
      app.buttons["switchPhysicsLab"].tap()
      XCTAssertTrue(app.staticTexts["Physics Lab"].waitForExistence(timeout: 8))
      app.buttons["closeLab"].tap()
      openLabChooser(app)
      if app.buttons["tourRange"].waitForExistence(timeout: 4) {
        app.buttons["tourRange"].tap()
        XCTAssertTrue(app.buttons["closeTour"].waitForExistence(timeout: 30))
        XCTAssertLessThan(app.frame.width, app.frame.height)
        capture("Portrait tour")
        app.buttons["closeTour"].tap()
      }
    }

    private func checkLabPanels(_ app: XCUIApplication, camera: String) {
      let panels = app.otherElements["labPanels"]
      guard panels.waitForExistence(timeout: 12) else {
        capture(camera + " no reading")
        XCTFail("Shot Lab should show the saved reading")
        return
      }
      XCTAssertFalse(app.webViews.firstMatch.exists)
      XCTAssertFalse(app.buttons["Game"].exists)
      XCTAssertTrue(app.buttons["labExpandCamera"].isHittable)
      capture(camera + " Live")
      app.buttons["labExpandCamera"].tap()
      XCTAssertFalse(panels.exists)
      app.buttons["labExpandCamera"].tap()
      panels.buttons["Numbers"].tap()
      XCTAssertTrue(app.staticTexts["Total deviation"].firstMatch.waitForExistence(timeout: 3)
        || app.staticTexts.containing(NSPredicate(format: "label CONTAINS 'Total deviation'")).firstMatch.exists)
      capture(camera + " Numbers")
      panels.buttons["Impact"].tap()
      XCTAssertTrue(app.staticTexts["Top view"].waitForExistence(timeout: 3))
      capture(camera + " Impact")
      panels.buttons["Live"].tap()
    }

    func testShotLabSwing() throws {
      let app = XCUIApplication()
      app.launchArguments.append("-legacyPlayFixture")
      app.launchArguments += ["-Dimple.gameCamera", "swing", "-portraitAutoReplay", "selected"]
      app.launch()
      let entry = app.buttons["shotLabMode"]
      XCTAssertTrue(entry.waitForExistence(timeout: 10))
      capture("Shot Lab Play")
      entry.tap()
      XCTAssertTrue(app.buttons["setUpCamera"].waitForExistence(timeout: 5))
      XCTAssertFalse(app.buttons["shotDelay"].exists)
      XCTAssertTrue(app.buttons["position.lead"].exists)
      capture("Shot Lab Setup")
      app.buttons["setUpCamera"].tap()
      guard app.staticTexts["portraitWatchStatus"].waitForExistence(timeout: 12) else {
        throw XCTSkip("Requires the portrait kit and a synthetic 7 iron full swing.")
      }
      // Two full 240 fps decode, encode, and analysis passes run on the simulator.
      waitForPortraitRead(app, timeout: 240)
      checkLabPanels(app, camera: "Swing")
      exitPortraitGame(app, finish: false)
      XCTAssertTrue(app.buttons["resumeLast"].label.contains("Shot Lab"))
      app.buttons["sessions"].tap()
      let session = app.buttons.matching(identifier: "sessionRow").firstMatch
      XCTAssertTrue(session.waitForExistence(timeout: 5))
      XCTAssertTrue(session.label.contains("Shot Lab"))
      session.tap()
      XCTAssertTrue(app.buttons["resumeSession"].waitForExistence(timeout: 5))
      capture("Shot Lab History")
      app.buttons["resumeSession"].tap()
      XCTAssertTrue(app.otherElements["labPanels"].waitForExistence(timeout: 12))
      waitForPortraitRead(app, count: 2, timeout: 240)
      exitPortraitGame(app)
    }

    func testShotLabHorizontal() throws {
      let app = XCUIApplication()
      app.launchArguments.append("-legacyPlayFixture")
      app.launch()
      XCTAssertTrue(app.buttons["shotLabMode"].waitForExistence(timeout: 10))
      app.buttons["shotLabMode"].tap()
      app.buttons["position.trail"].tap()
      app.buttons["setUpCamera"].tap()
      XCTAssertTrue(app.buttons["primary"].waitForExistence(timeout: 10))
      if app.staticTexts["Capture only · Example scoring retired"].exists || app.staticTexts["Capture only · 3D detector unavailable"].exists {
        throw XCTSkip("Requires the local camera model.")
      }
      app.buttons["primary"].tap()
      XCTAssertTrue(app.buttons["nextExample"].waitForExistence(timeout: 60))
      checkLabPanels(app, camera: "Horizontal")
      app.buttons["roundMenu"].tap()
      app.buttons["Save & exit"].tap()
      XCTAssertTrue(app.buttons["resumeLast"].waitForExistence(timeout: 8))
      XCTAssertTrue(app.buttons["resumeLast"].label.contains("Shot Lab"))
      app.buttons["resumeLast"].tap()
      XCTAssertTrue(app.buttons["primary"].waitForExistence(timeout: 10))
      XCTAssertGreaterThan(app.frame.width, app.frame.height)
      app.buttons["exitGame"].tap()
    }

    func testOptionalPortraitCourseAndPin() throws {
      for (id, name) in [("course", "Play a Course"), ("closest", "Closest to the Pin")] {
        let app = XCUIApplication()
        app.launchArguments.append("-legacyPlayFixture")
        app.launchArguments += ["-Dimple.gameCamera", "swing"]
        app.launchArguments += ["-portraitAutoReplay", "selected", "-SwingScope.shotDisplayDelay", "0"]
        app.launch()
        openGame(id, in: app)
        XCTAssertTrue(app.buttons["setUpCamera"].waitForExistence(timeout: 5))
        app.buttons["setUpCamera"].tap()
        guard app.staticTexts["portraitWatchStatus"].waitForExistence(timeout: 12) else {
          throw XCTSkip("Provision the portrait kit and a synthetic 7 iron full swing.")
        }
        if id == "course" {
          XCTAssertTrue(app.staticTexts.containing(NSPredicate(format: "label BEGINSWITH 'Hole '")).firstMatch.exists)
        } else {
          XCTAssertTrue(app.staticTexts[name].exists)
        }
        XCTAssertLessThan(app.frame.width, app.frame.height)
        waitForPortraitRead(app)
        app.buttons["Game"].tap()
        capture("Portrait flight " + id)
        if id == "closest" {
          let page = app.webViews.firstMatch
          let expand = page.buttons["Expand map"]
          XCTAssertTrue(expand.waitForExistence(timeout: 8))
          XCTAssertLessThan(expand.frame.width, app.frame.width * 0.3)
          XCTAssertTrue(expand.isHittable)
          capture("Portrait pin result")
          expand.tap()
          let target = page.switches["125 yards"]
          XCTAssertTrue(target.waitForExistence(timeout: 4))
          capture("Portrait pin map")
          target.tap()
          XCTAssertTrue(page.buttons["Choose target, 125 yards"].waitForExistence(timeout: 5))
          XCTAssertTrue(expand.isHittable)
          page.buttons["Choose target, 125 yards"].tap()
          XCTAssertTrue(target.waitForExistence(timeout: 4))
          page.buttons["Close map"].tap()
          XCTAssertTrue(page.buttons["Choose target, 125 yards"].waitForExistence(timeout: 4))
          capture("Portrait pin address")
        }
        exitPortraitGame(app, finish: id != "course")
        app.terminate()
      }
    }

    func testSideVideoWithoutCalibrationOrBallLock() {
      for position in ["trail", "lead"] {
        let app = XCUIApplication()
        app.launchArguments += ["-recordOnlyFixture", "-Dimple." + position + "LensFeet", "0"]
        app.launch()
        openGame("morePlay", in: app)
        openGame("fullSwing", in: app)
        openGame("position." + position, in: app)
        openGame("setUpCamera", in: app)
        let quick = app.buttons["quickCollection"]
        XCTAssertTrue(quick.waitForExistence(timeout: 8))
        XCTAssertTrue(quick.isEnabled)
        XCTAssertTrue(app.buttons["portraitEnterHeight"].exists)
        XCTAssertFalse(app.buttons["startPortraitAuto"].exists)
        capture("Record without setup " + position)
        quick.tap()
        let failure = app.staticTexts["portraitStanceHint"]
        let error = expectation(for: NSPredicate(format: "label CONTAINS 'Camera is not ready'"),
                                evaluatedWith: failure)
        wait(for: [error], timeout: 6)
        XCTAssertTrue(quick.isEnabled)
        XCTAssertFalse(app.buttons["stopCollection"].exists)
        app.terminate()
      }
    }

    func testAlignedSideRecordingUsesLandscapeSensorPoints() {
      for position in ["trail", "lead"] {
        let app = XCUIApplication()
        app.launchArguments += ["-recordOnlyFixture", "-Dimple." + position + "LensFeet",
          position == "lead" ? "5.5" : "3"]
        app.launch()
        openGame("morePlay", in: app)
        openGame("fullSwing", in: app)
        openGame("position." + position, in: app)
        openGame("setUpCamera", in: app)
        openGame("portraitQuickAim", in: app)
        let area = app.descendants(matching: .any)["portraitZone"].firstMatch
        XCTAssertTrue(area.waitForExistence(timeout: 5))
        XCTAssertGreaterThan(area.frame.width, area.frame.height)
        let lead = position == "lead"
        area.coordinate(withNormalizedOffset: CGVector(dx: lead ? 0.25 : 0.4, dy: lead ? 0.6 : 0.8)).tap()
        XCTAssertTrue(app.buttons["Undo"].waitForExistence(timeout: 3))
        area.coordinate(withNormalizedOffset: CGVector(dx: lead ? 0.75 : 0.5, dy: lead ? 0.6 : 0.5)).tap()
        let start = app.buttons["startCollection"]
        XCTAssertTrue(start.waitForExistence(timeout: 5))
        XCTAssertTrue(start.isEnabled && start.isHittable)
        capture("Aligned video " + position)
        start.tap()
        let error = expectation(for: NSPredicate(format: "label CONTAINS 'Camera is not ready'"),
                                evaluatedWith: app.staticTexts["portraitStanceHint"])
        wait(for: [error], timeout: 6)
        XCTAssertTrue(start.isEnabled)
        app.terminate()
      }
    }

    func testLeadRoundStartsWithAnEmptyMat() {
      let app = XCUIApplication()
      app.launchArguments += ["-testImpactSetup", "-Dimple.leadLensFeet", "0", "-Dimple.lead.teeMM.8 iron", "unset"]
      app.launch()
      openGame("course", in: app)
      XCTAssertTrue(app.staticTexts["leadNotice"].waitForExistence(timeout: 5))
      openGame("setUpCamera", in: app)
      let start = app.buttons["startImpact"]
      XCTAssertTrue(app.descendants(matching: .any)["sideBallTarget"].waitForExistence(timeout: 8))
      XCTAssertFalse(start.exists)
      openGame("impactHeightOptions", in: app)
      openGame("Enter height manually", in: app)
      let field = app.alerts.textFields.firstMatch
      XCTAssertTrue(field.waitForExistence(timeout: 5))
      field.typeText("5.5")
      app.alerts.buttons["Set height"].tap()
      openGame("strikeAim", in: app)
      let frame = app.descendants(matching: .any)["strikeZone"].firstMatch
      XCTAssertTrue(frame.waitForExistence(timeout: 5))
      // The setup is drawn clockwise inside its portrait cover.
      let near = frame.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.25))
      near.tap()
      XCTAssertTrue(app.buttons["Undo"].waitForExistence(timeout: 3))
      app.buttons["Undo"].tap()
      near.tap()
      frame.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.75)).tap()
      XCTAssertTrue(start.waitForExistence(timeout: 5))
      XCTAssertEqual(start.label, "Start round")
      XCTAssertTrue(start.isEnabled && start.isHittable)
      capture("Lead round ready")
      start.tap()
      XCTAssertTrue(app.buttons["impactKeepRecent"].waitForExistence(timeout: 45))
      capture("Lead watching")
      chooseClub("8 iron", group: "Irons", using: "impactClub", in: app)
      XCTAssertTrue(app.buttons["impactKeepRecent"].waitForExistence(timeout: 5))
      capture("Lead watching with 8 iron")
    }

    func testRecordOnlyStartsWithoutBallLock() throws {
      let app = XCUIApplication()
      app.launchArguments += ["-recordOnlyFixture", "-Dimple.behindLensFeet", "3.5"]
      app.launch()
      openGame("morePlay", in: app)
      openGame("fullSwing", in: app)
      openGame("position.behind", in: app)
      openGame("setUpCamera", in: app)
      let area = app.descendants(matching: .any)["portraitZone"].firstMatch
      XCTAssertTrue(area.waitForExistence(timeout: 8))
      let start = app.buttons["startCollection"]
      XCTAssertFalse(start.exists)
      app.buttons["portraitQuickAim"].tap()
      let near = area.coordinate(withNormalizedOffset: CGVector(dx: 0.55, dy: 0.80))
      near.tap()
      XCTAssertTrue(app.buttons["Undo"].waitForExistence(timeout: 3))
      app.buttons["Undo"].tap()
      XCTAssertFalse(start.exists)
      XCTAssertTrue(app.staticTexts["Tap the near point"].waitForExistence(timeout: 3))
      near.tap()
      XCTAssertTrue(app.staticTexts["Tap the far point"].waitForExistence(timeout: 3))
      area.coordinate(withNormalizedOffset: CGVector(dx: 0.55, dy: 0.68)).tap()
      XCTAssertTrue(start.waitForExistence(timeout: 3))
      XCTAssertTrue(start.isEnabled)
      XCTAssertEqual(start.label, "Start recording")
      XCTAssertFalse(app.buttons["startPortraitAuto"].exists)
      XCTAssertTrue(app.staticTexts["portraitStanceHint"].label.contains("No ball detection"))
      capture("Record only aligned")
      // A simulator fixture provides framing but no live camera. Fail visibly
      // and allow retry instead of counting down or claiming a video exists.
      start.tap()
      let failure = app.staticTexts["portraitStanceHint"]
      let error = expectation(for: NSPredicate(format: "label CONTAINS 'Camera is not ready'"),
                              evaluatedWith: failure)
      wait(for: [error], timeout: 5)
      XCTAssertTrue(start.isEnabled)
      XCTAssertFalse(app.buttons["stopCollection"].exists)
    }

    func testOptionalPortraitHittingZone() throws {
      let app = XCUIApplication()
      app.launchArguments += [
        "-openFullSwing", "-openTrailArm", "-portraitZoneFixture", "-SwingScope.shotDisplayDelay", "0",
        "-Dimple.behindLensFeet", "2.95",
      ]
      app.launch()
      let area = app.descendants(matching: .any)["portraitZone"].firstMatch
      guard area.waitForExistence(timeout: 10) else {
        throw XCTSkip("Provision the portrait kit and a synthetic 7 iron full swing.")
      }
      let upright = expectation(
        for: NSPredicate { _, _ in
          app.frame.height > app.frame.width && area.frame.width > app.frame.width * 0.5
        }, evaluatedWith: app)
      wait(for: [upright], timeout: 10)
      let auto = app.buttons["startPortraitAuto"]
      let outline = app.descendants(matching: .any)["portraitStanceGuide"].firstMatch
      XCTAssertTrue(outline.waitForExistence(timeout: 4))
      let lane = app.descendants(matching: .any)["portraitAimLane"].firstMatch
      XCTAssertTrue(lane.waitForExistence(timeout: 4))
      XCTAssertEqual(lane.value as? String, "Camera aim")
      XCTAssertTrue(app.buttons["portraitQuickAim"].isEnabled)
      XCTAssertFalse(auto.exists)
      let a = area.coordinate(withNormalizedOffset: CGVector(dx: 0.718, dy: 0.85))
      let b = area.coordinate(withNormalizedOffset: CGVector(dx: 0.735, dy: 0.70))
      a.press(forDuration: 0.2, thenDragTo: b)
      XCTAssertTrue(outline.exists)
      app.buttons["portraitQuickAim"].tap()
      XCTAssertFalse(lane.exists)
      XCTAssertFalse(auto.exists)
      let near = area.coordinate(withNormalizedOffset: CGVector(dx: 0.55, dy: 0.80))
      near.tap()
      XCTAssertTrue(app.buttons["Undo"].waitForExistence(timeout: 3))
      app.buttons["Undo"].tap()
      XCTAssertTrue(app.staticTexts["Tap the near point"].waitForExistence(timeout: 3))
      near.tap()
      XCTAssertTrue(app.staticTexts["Tap the far point"].waitForExistence(timeout: 3))
      XCTAssertFalse(auto.exists)
      area.coordinate(withNormalizedOffset: CGVector(dx: 0.55, dy: 0.68)).tap()
      XCTAssertTrue(auto.waitForExistence(timeout: 3))
      XCTAssertTrue(auto.isEnabled)
      XCTAssertTrue(lane.waitForExistence(timeout: 3))
      XCTAssertEqual(lane.value as? String, "Floor aim")
      capture("Portrait floor aim")
      b.tap()
      capture("Portrait zone selected")
      auto.tap()
      XCTAssertTrue(app.staticTexts["portraitWatchStatus"].waitForExistence(timeout: 8))
      // The simulator decodes, records and analyzes the full 240 fps fixture.
      waitForPortraitRead(app, timeout: 240)
      XCTAssertTrue(app.buttons["portraitLiveClub"].exists)
      capture("Portrait zone flight")
      app.buttons["Camera"].tap()
      XCTAssertTrue(app.buttons["Camera"].isSelected)
      XCTAssertTrue(lane.waitForExistence(timeout: 3))
      XCTAssertFalse(area.exists, "The live zone must be read-only.")
      app.buttons["Game"].tap()
      XCTAssertTrue(app.buttons["Game"].isSelected)
      XCTAssertFalse(lane.exists)
      app.buttons["Auto"].tap()
      XCTAssertTrue(app.buttons["Auto"].isSelected)
      exitPortraitGame(app)
    }

    func testOptionalHandsFreeDuringRange() throws {
      let app = XCUIApplication()
      app.launchArguments.append("-legacyPlayFixture")
      app.launchArguments += [
        "-Dimple.gameCamera", "swing", "-Dimple.speakShots", "YES", "-Dimple.commands", "NO",
        "-Dimple.clubScan", "NO", "-portraitAutoReplay", "selected", "-SwingScope.shotDisplayDelay", "0",
      ]
      app.launch()
      XCTAssertTrue(app.buttons["range"].waitForExistence(timeout: 15))
      app.buttons["range"].tap()
      XCTAssertTrue(app.buttons["setUpCamera"].waitForExistence(timeout: 8))
      app.buttons["setUpCamera"].tap()
      guard app.staticTexts["portraitWatchStatus"].waitForExistence(timeout: 20) else {
        throw XCTSkip("Provision a synthetic portrait 7 iron swing and the portrait models.")
      }
      waitForPortraitRead(app, timeout: 200)
      let controls = app.buttons["handsFree"]
      XCTAssertTrue(controls.isHittable)
      capture("Range after a read")
      controls.tap()
      let repeatResult = app.buttons["Repeat last result"]
      XCTAssertTrue(repeatResult.waitForExistence(timeout: 6))
      XCTAssertTrue(repeatResult.isEnabled)
      capture("Range voice controls")
      repeatResult.tap()
      controls.tap()
      let speak = app.descendants(matching: .any).matching(
        NSPredicate(format: "identifier == 'speakShots' OR label == 'Speak shot results'")
      ).firstMatch
      XCTAssertTrue(speak.waitForExistence(timeout: 6))
      speak.tap()
      XCTAssertFalse((controls.value as? String ?? "").contains("Spoken results"))
      XCTAssertTrue(app.staticTexts["portraitWatchStatus"].exists)
    }

    func testOptionalPortraitAutoRange() throws {
      let app = XCUIApplication()
      app.launchArguments.append("-legacyPlayFixture")
      app.launchArguments += ["-Dimple.gameCamera", "swing"]
      app.launchArguments += [
        "-portraitAutoReplay", "selected",
        "-SwingScope.shotDisplayDelay", "0",
      ]
      app.launch()
      XCTAssertTrue(app.buttons["range"].waitForExistence(timeout: 10))
      app.buttons["range"].tap()
      XCTAssertTrue(app.buttons["setUpCamera"].waitForExistence(timeout: 5))
      app.buttons["setUpCamera"].tap()
      let watch = app.staticTexts["portraitWatchStatus"]
      guard watch.waitForExistence(timeout: 9) else {
        throw XCTSkip("Provision the portrait kit and a synthetic 7 iron full swing.")
      }
      waitForPortraitRead(app)
      XCTAssertTrue(app.staticTexts["Range"].exists)
      XCTAssertTrue(app.buttons["portraitSessionMenu"].exists)
      capture("Automatic range shot")
      app.buttons["Game"].tap()
      let page = app.webViews.firstMatch
      let expand = page.buttons["Expand map"]
      XCTAssertTrue(expand.waitForExistence(timeout: 25))
      XCTAssertLessThan(expand.frame.width, app.frame.width * 0.3)
      expand.tap()
      XCTAssertTrue(page.buttons["Close map"].waitForExistence(timeout: 4))
      XCTAssertEqual(watch.label, "Paused")
      page.coordinate(withNormalizedOffset: CGVector(dx: 0.55, dy: 0.35)).tap()
      XCTAssertTrue(expand.waitForExistence(timeout: 4))
      capture("Portrait range aim")
      app.buttons["portraitViews"].tap()
      app.buttons["Data"].tap()
      XCTAssertTrue(app.segmentedControls["inspectionView"].waitForExistence(timeout: 8))
      XCTAssertTrue(app.segmentedControls.buttons["Data"].isSelected)
      XCTAssertTrue(app.staticTexts["Simulated flight"].waitForExistence(timeout: 5))
      capture("Range shot data")
      app.segmentedControls["inspectionView"].buttons["Impact"].tap()
      XCTAssertTrue(app.staticTexts["Top view"].waitForExistence(timeout: 5))
      capture("Range shot impact")
      app.buttons["closeImpact"].tap()
      XCTAssertTrue(app.buttons["Game"].waitForExistence(timeout: 5))
      XCTAssertTrue(app.buttons["Game"].isSelected)
      exitPortraitGame(app)
      XCTAssertFalse(watch.exists)
      app.buttons["sessions"].tap()
      app.buttons["clips"].tap()
      let play = app.buttons["Play swing"].firstMatch
      XCTAssertTrue(play.waitForExistence(timeout: 5))
      play.tap()
      let tracer = app.buttons["toggleTracer"]
      XCTAssertTrue(tracer.waitForExistence(timeout: 12))
      XCTAssertEqual(tracer.value as? String, "On")
      tracer.tap()
      XCTAssertEqual(tracer.value as? String, "Off")
      tracer.tap()
      app.buttons["portraitZoom"].tap()
      app.sliders["Replay time"].adjust(toNormalizedSliderPosition: 0.95)
      capture("Portrait impact paths")
      inspectContact(app)
      app.buttons["impactReplay"].tap()
      app.buttons["impactAnalysis"].tap()
      XCTAssertTrue(app.buttons["closeImpact"].waitForExistence(timeout: 5))
      XCTAssertTrue(app.staticTexts["Top view"].exists)
      capture("Portrait delivery")
      app.buttons["closeImpact"].tap()
      let motion = app.buttons["motionToggle"]
      XCTAssertTrue(motion.waitForExistence(timeout: 30))
      motion.tap()
      let details = app.buttons["motionDetails"]
      XCTAssertTrue(details.waitForExistence(timeout: 100))
      app.buttons["Previous sample"].tap()
      details.tap()
      XCTAssertTrue(app.buttons["closeMotion"].waitForExistence(timeout: 8))
      capture("Swing motion measurements")
      app.buttons["closeMotion"].tap()
      XCTAssertTrue(motion.waitForExistence(timeout: 10))
      motion.tap()
      XCTAssertTrue(details.waitForNonExistence(timeout: 5))
      app.buttons["closeVideo"].tap()
      XCTAssertTrue(play.waitForExistence(timeout: 5))
    }

    private func inspectContact(_ app: XCUIApplication) {
      let clock = app.staticTexts["replayClock"]
      let end = clock.label
      app.buttons["inspectFace"].tap()
      let changed = expectation(for: NSPredicate(format: "label != %@", end), evaluatedWith: clock)
      wait(for: [changed], timeout: 5)
      XCTAssertEqual(app.buttons["replayPlay"].label, "Play")
      capture("Portrait face")
      app.buttons["replayFullSwing"].tap()
      XCTAssertEqual(app.buttons["portraitZoom"].label, "Close-up")
    }

    func testOptionalSavedPortraitMotion() throws {
      let app = XCUIApplication()
      app.launch()
      app.buttons["sessions"].tap()
      app.buttons["clips"].tap()
      let play = app.buttons["Play swing"].firstMatch
      guard play.waitForExistence(timeout: 5) else { throw XCTSkip("Requires a portrait clip.") }
      play.tap()
      let motion = app.buttons["motionToggle"]
      XCTAssertTrue(motion.waitForExistence(timeout: 75))
      XCTAssertEqual(app.buttons["toggleTracer"].value as? String, "On")
      let tracked = expectation(for: NSPredicate(format: "value == 'On'"), evaluatedWith: motion)
      wait(for: [tracked], timeout: 240)
      XCTAssertFalse(app.buttons["motionDetails"].exists)
      app.buttons["toggleTracer"].tap()
      XCTAssertEqual(motion.value as? String, "Off")
      app.buttons["toggleTracer"].tap()
      XCTAssertEqual(motion.value as? String, "On")
      motion.tap()
      XCTAssertTrue(app.buttons["motionDetails"].waitForExistence(timeout: 5))
      capture("Behind automatic motion")
      motion.tap()
    }

    func testOptionalSavedPortraitReplay() throws {
      let app = XCUIApplication()
      app.launch()
      app.buttons["sessions"].tap()
      app.buttons["clips"].tap()
      let play = app.buttons["Play swing"].firstMatch
      guard play.waitForExistence(timeout: 5) else { throw XCTSkip("Requires an analyzed portrait clip.") }
      play.tap()
      guard app.buttons["inspectFace"].waitForExistence(timeout: 45) else {
        throw XCTSkip("Requires a saved result with a face estimate.")
      }
      app.buttons["portraitZoom"].tap()
      app.sliders["Replay time"].adjust(toNormalizedSliderPosition: 0.95)
      inspectContact(app)
      app.buttons["impactAnalysis"].tap()
      XCTAssertTrue(app.buttons["closeImpact"].waitForExistence(timeout: 5))
      XCTAssertTrue(app.staticTexts["Top view"].exists)
      capture("Portrait delivery")
    }

    private func openClubPicker(_ id: String, in app: XCUIApplication, captureAs name: String? = nil) {
      let control = app.buttons[id]
      XCTAssertTrue(control.waitForExistence(timeout: 8), id)
      // The control can exist before the full-screen cover finishes rotating.
      let ready = expectation(for: NSPredicate { _, _ in control.isEnabled && control.isHittable },
                              evaluatedWith: control)
      wait(for: [ready], timeout: 5)
      control.tap()
      let picker = app.descendants(matching: .any)["clubPicker"].firstMatch
      XCTAssertTrue(picker.waitForExistence(timeout: 5), id)
      if let name { capture(name) }
    }

    private func finishClubPicker(_ action: String, in app: XCUIApplication) {
      let option = app.buttons[action]
      XCTAssertTrue(option.waitForExistence(timeout: 4), action)
      XCTAssertTrue(option.isEnabled && option.isHittable, action)
      option.tap()
      let picker = app.descendants(matching: .any)["clubPicker"].firstMatch
      XCTAssertTrue(picker.waitForNonExistence(timeout: 4), "One tap on \(action) should dismiss the picker")
    }

    private func chooseClub(_ club: String, group: String, using id: String, in app: XCUIApplication) {
      openClubPicker(id, in: app)
      let category = app.buttons[group]
      XCTAssertTrue(category.waitForExistence(timeout: 4), group)
      category.tap()
      finishClubPicker(club, in: app)
      XCTAssertEqual(app.buttons[id].value as? String, club)
    }

    // This portrait-sized fixture hosts the standard Trail control at the live game's low anchor.
    func testPortraitClubSelection() throws {
      let app = XCUIApplication()
      app.launchArguments += [
        "-testClubSelection", "-SwingScope.liveClub", "7 iron",
        "-Dimple.trail.teeMM.7 iron", "unset", "-Dimple.trail.teeMM.8 iron", "unset",
        "-Dimple.trail.teeMM.9 iron", "unset", "-Dimple.trail.teeMM.GW 52°", "unset",
      ]
      app.launch()
      let picker = app.buttons["liveClub"]
      XCTAssertTrue(picker.waitForExistence(timeout: 8))
      XCTAssertLessThan(app.frame.width, app.frame.height)
      XCTAssertEqual(picker.value as? String, "7 iron")
      openClubPicker("liveClub", in: app, captureAs: "Trail club picker")
      for group in ["Irons", "Woods", "Hybrids", "Wedges", "Lofts"] {
        XCTAssertTrue(app.buttons[group].isHittable, group)
      }
      for number in 2...9 {
        XCTAssertTrue(app.buttons["\(number) iron"].isHittable, "\(number) iron")
      }
      finishClubPicker("9 iron", in: app)
      XCTAssertEqual(picker.value as? String, "9 iron")
      for name in ["8 iron", "7 iron"] {
        chooseClub(name, group: "Irons", using: "liveClub", in: app)
      }

      // An argument-domain Driver height would mask the value saved by the editor.
      openClubPicker("liveClub", in: app)
      app.buttons["Woods"].tap()
      finishClubPicker("Driver", in: app)
      let tee = app.steppers["teeStepper"]
      XCTAssertFalse(tee.exists)
      let initial = try XCTUnwrap(picker.value as? String)
      let millimeters = try XCTUnwrap(Int(initial.dropFirst("Driver, tee ".count).dropLast(" mm".count)))
      XCTAssertEqual(initial, "Driver, tee \(millimeters) mm")
      let change = millimeters == 0 ? 1 : -1
      openClubPicker("liveClub", in: app)
      app.buttons["editClubTee"].tap()
      XCTAssertTrue(tee.waitForExistence(timeout: 3))
      tee.buttons[change > 0 ? "teeStepper-Increment" : "teeStepper-Decrement"].tap()
      capture("Trail tee editor")
      finishClubPicker("Apply", in: app)
      XCTAssertTrue(tee.waitForNonExistence(timeout: 3))
      let edited = "Driver, tee \(millimeters + change) mm"
      XCTAssertEqual(picker.value as? String, edited)
      chooseClub("GW 52°", group: "Lofts", using: "liveClub", in: app)
      openClubPicker("liveClub", in: app)
      app.buttons["Woods"].tap()
      finishClubPicker("Driver", in: app)
      XCTAssertEqual(picker.value as? String, edited)
      openClubPicker("liveClub", in: app)
      app.buttons["editClubTee"].tap()
      XCTAssertTrue(tee.waitForExistence(timeout: 3))
      tee.buttons[change > 0 ? "teeStepper-Decrement" : "teeStepper-Increment"].tap()
      finishClubPicker("Apply", in: app)
      XCTAssertEqual(picker.value as? String, initial)
      openClubPicker("liveClub", in: app)
      finishClubPicker("Clear club", in: app)
      XCTAssertEqual(picker.value as? String, "No club")
    }

    func testTrailSetupClubSelection() {
      let app = XCUIApplication()
      app.launchArguments.append("-legacyPlayFixture")
      app.launchArguments += [
        "-testEmptyZone", "-Dimple.trailLensFeet", "3", "-Dimple.trail.teeMM.8 iron", "unset",
      ]
      app.launch()
      openGame("range", in: app)
      openGame("position.trail", in: app)
      openGame("setUpCamera", in: app)
      chooseClub("8 iron", group: "Irons", using: "liveClub", in: app)
      XCTAssertGreaterThan(app.frame.width, app.frame.height)
      openClubPicker("liveClub", in: app, captureAs: "Trail landscape club picker")
      XCTAssertTrue(app.buttons["Irons"].isSelected)
      XCTAssertTrue(app.buttons["8 iron"].isSelected)
      finishClubPicker("Close club picker", in: app)
      XCTAssertEqual(app.buttons["liveClub"].value as? String, "8 iron")
      let aim = app.buttons["trailQuickAim"]
      XCTAssertTrue(aim.waitForExistence(timeout: 5))
      aim.tap()
      XCTAssertEqual(aim.label, "Cancel alignment")
      aim.tap()
      XCTAssertEqual(aim.label, "Align target")
    }

    func testBehindLiveClubSelection() throws {
      let app = XCUIApplication()
      app.launchArguments += ["-testClubSelection", "-testBehindClubs"]
      app.launch()
      let club = app.buttons["portraitLiveClub"]
      if !club.waitForExistence(timeout: 8), app.staticTexts["behindClubKitMissing"].exists {
        throw XCTSkip("Requires the local portrait models.")
      }
      XCTAssertTrue(club.exists)
      XCTAssertEqual(club.value as? String, "No club")
      XCTAssertTrue(app.staticTexts["portraitWatchStatus"].exists)
      openClubPicker("portraitLiveClub", in: app, captureAs: "Behind club picker")
      XCTAssertTrue(app.buttons["Irons"].isSelected)
      finishClubPicker("7 iron", in: app)
      XCTAssertEqual(club.value as? String, "7 iron")
      chooseClub("9 iron", group: "Irons", using: "portraitLiveClub", in: app)
      chooseClub("Driver", group: "Woods", using: "portraitLiveClub", in: app)
      chooseClub("GW 50°", group: "Lofts", using: "portraitLiveClub", in: app)
      openClubPicker("portraitLiveClub", in: app)
      app.buttons["Wedges"].tap()
      finishClubPicker("Close club picker", in: app)
      XCTAssertEqual(club.value as? String, "GW 50°")
      XCTAssertTrue(app.staticTexts["portraitWatchStatus"].exists)
      capture("Behind selected loft")
    }

    func testLeadClubSelection() {
      let app = XCUIApplication()
      app.launchArguments += [
        "-testImpactSetup", "-Dimple.leadLensFeet", "5", "-SwingScope.liveClub", "7 iron",
        "-Dimple.lead.teeMM.9 iron", "unset", "-Dimple.lead.teeMM.PW", "unset",
      ]
      app.launch()
      openGame("range", in: app)
      XCTAssertTrue(app.staticTexts["leadNotice"].waitForExistence(timeout: 5))
      openGame("setUpCamera", in: app)
      openGame("impactHeightOptions", in: app)
      openGame("Use manual height (5 ft)", in: app)
      openClubPicker("impactClub", in: app, captureAs: "Lead club picker")
      app.buttons["Irons"].tap()
      finishClubPicker("9 iron", in: app)
      XCTAssertEqual(app.buttons["impactClub"].value as? String, "9 iron")
      chooseClub("PW", group: "Wedges", using: "impactClub", in: app)
      let aim = app.buttons["strikeAim"]
      XCTAssertTrue(aim.waitForExistence(timeout: 5))
      aim.tap()
      XCTAssertEqual(aim.label, "Cancel alignment")
      aim.tap()
      XCTAssertEqual(aim.label, "Align target")
    }

    func testCloseTrailClubSelection() {
      let app = XCUIApplication()
      app.launchArguments.append("-legacyPlayFixture")
      app.launchArguments.append("-testImpactSetup")
      app.launch()
      openGame("range", in: app)
      openGame("position.trail", in: app)
      openGame("horizontalClose", in: app)
      openGame("closeDriver", in: app)
      openClubPicker("impactClub", in: app, captureAs: "Close Trail club picker")
      XCTAssertFalse(app.buttons["9 iron"].exists)
      XCTAssertFalse(app.buttons["Clear club"].exists)
      XCTAssertTrue(app.buttons["Driver"].exists)
      finishClubPicker("7 iron", in: app)
      XCTAssertEqual(app.buttons["impactClub"].value as? String, "7 iron")
      openClubPicker("impactClub", in: app)
      finishClubPicker("Driver", in: app)
      XCTAssertEqual(app.buttons["impactClub"].value as? String, "Driver")
    }

    func testRecordOnlyClubSelection() {
      for position in ["behind", "trail", "lead"] {
        let app = XCUIApplication()
        app.launchArguments += ["-recordOnlyFixture", "-Dimple." + position + "LensFeet", "0"]
        app.launch()
        openGame("morePlay", in: app)
        openGame("fullSwing", in: app)
        openGame("position." + position, in: app)
        openGame("setUpCamera", in: app)
        openClubPicker("recordClub", in: app, captureAs: "Record only club picker " + position)
        app.buttons["Irons"].tap()
        finishClubPicker("8 iron", in: app)
        XCTAssertEqual(app.buttons["recordClub"].value as? String, "8 iron")
        chooseClub("4 hybrid", group: "Hybrids", using: "recordClub", in: app)
        let quick = app.buttons["quickCollection"]
        XCTAssertTrue(quick.waitForExistence(timeout: 4))
        XCTAssertTrue(quick.isEnabled)
        XCTAssertFalse(app.buttons["startPortraitAuto"].exists)
        app.terminate()
      }
    }
  #endif

  // Walk through the same Metal view as it moves from Tour to the lab and live game.
  // Opt in only with the simulator engine installed, never write test rounds to a phone.
  func testEmbeddedDisplay() throws {
    #if targetEnvironment(simulator)
      let app = XCUIApplication()
      app.launchArguments.append("-exampleRecorder")
      app.launch()
      openLabChooser(app)
      let tour = app.buttons["tourRange"]
      XCTAssertTrue(tour.waitForExistence(timeout: 10), "The simulator must include Unity")
      capture("Unified home")
      tour.tap()
      let done = app.buttons["closeTour"]
      XCTAssertTrue(done.waitForExistence(timeout: 45))
      // Allow for cold Metal startup and the additive Tour scene load.
      sleep(12)
      capture("Tour practice")
      done.tap()
      openLabChooser(app)
      let lab = app.buttons["shotLab"]
      XCTAssertTrue(lab.waitForExistence(timeout: 8))
      lab.tap()
      let web = app.webViews.firstMatch
      let play = web.buttons["Play shot"]
      XCTAssertTrue(play.waitForExistence(timeout: 25))
      sleep(3)
      capture("Lab preview")
      play.tap()
      sleep(2)
      capture("Lab flight")
      XCTAssertTrue(play.waitForExistence(timeout: 20))
      app.buttons["closeLab"].tap()
      for mode in ["range", "closest", "course"] {
        openGame(mode, in: app)
        app.buttons["previewMode"].tap()
        let hit = web.buttons["Hit shot"]
        XCTAssertTrue(hit.waitForExistence(timeout: 25))
        sleep(2)
        capture(mode + " tee")
        if mode == "range" {
          hit.tap()
          sleep(2)
          capture("Range flight")
          XCTAssertTrue(
            web.staticTexts.containing(NSPredicate(format: "label CONTAINS 'yd carry'"))
              .firstMatch.waitForExistence(timeout: 40))
          capture("Range summary")
        }
        app.buttons["roundMenu"].tap()
        app.buttons["Save & exit"].tap()
      }
      openLabChooser(app)
      XCTAssertTrue(tour.waitForExistence(timeout: 10))
    #endif
  }

  func testShotLab() {
    let app = XCUIApplication()
    app.launchArguments.append("-exampleRecorder")
    app.launch()
    let hasSession = app.buttons["resumeLast"].exists
    openLabChooser(app)
    let lab = app.buttons["shotLab"]
    XCTAssertTrue(lab.waitForExistence(timeout: 10))
    lab.tap()
    let web = app.webViews.firstMatch
    let play = web.buttons["Play shot"]
    XCTAssertTrue(play.waitForExistence(timeout: 25))
    XCTAssertFalse(web.buttons["Record swing"].exists)
    capture("Stock driver")
    let path = web.sliders["Club path"]
    XCTAssertTrue(path.waitForExistence(timeout: 5))
    // WebKit sliders expose their frame but not UIKit's scrubber attributes.
    func drag(_ element: XCUIElement, from: CGFloat, to: CGFloat) {
      let start = element.coordinate(withNormalizedOffset: CGVector(dx: from, dy: 0.5))
      let end = element.coordinate(withNormalizedOffset: CGVector(dx: to, dy: 0.5))
      start.press(forDuration: 0.12, thenDragTo: end)
    }
    drag(path, from: 0.5, to: 0.65)
    drag(web.sliders["Face angle"], from: 0.5, to: 0.45)
    drag(web.sliders["Clubhead speed"], from: 0.68, to: 0.75)
    let face = web.otherElements["Drag impact from heel to toe or low to high"]
    drag(face, from: 0.5, to: 0.71)
    XCTAssertTrue(
      web.staticTexts.containing(NSPredicate(format: "label CONTAINS 'toe'"))
        .firstMatch.waitForExistence(timeout: 3))
    XCTAssertFalse(web.staticTexts["106 mph"].exists)
    XCTAssertTrue(
      web.staticTexts.containing(NSPredicate(format: "label ENDSWITH 'yd L'"))
        .firstMatch.waitForExistence(timeout: 3))
    capture("Edited delivery")
    play.tap()
    XCTAssertTrue(play.waitForNonExistence(timeout: 4))
    capture("Test flight")
    XCTAssertTrue(play.waitForExistence(timeout: 20))
    web.buttons["Reset"].tap()
    XCTAssertTrue(web.staticTexts["106 mph"].waitForExistence(timeout: 3))
    app.buttons["closeLab"].tap()
    XCTAssertTrue(lab.waitForExistence(timeout: 5))
    XCTAssertEqual(hasSession, app.buttons["resumeLast"].exists)
  }

  func openRangeRecorder(_ app: XCUIApplication) {
    app.buttons["range"].tap()
    app.buttons["previewMode"].tap()
    if app.webViews.firstMatch.waitForExistence(timeout: 3) {
      let capture = app.webViews.firstMatch.buttons["Record swing"]
      XCTAssertTrue(capture.waitForExistence(timeout: 20))
      capture.tap()
    }
  }
  func anotherShot(_ app: XCUIApplication) {
    if app.alerts.firstMatch.waitForExistence(timeout: 2) {
      app.alerts.firstMatch.buttons["OK"].tap()
    }
    let web = app.webViews.firstMatch
    if web.waitForExistence(timeout: 3) {
      let button = web.buttons["Record swing"]
      XCTAssertTrue(button.waitForExistence(timeout: 12))
      let enabled = expectation(for: NSPredicate(format: "enabled == true"), evaluatedWith: button)
      wait(for: [enabled], timeout: 15)
      button.tap()
    }
  }
  func testClosestToPin() {
    let app = XCUIApplication()
    app.launchArguments.append("-exampleRecorder")
    app.launch()
    let closest = app.buttons["closest"]
    XCTAssertTrue(closest.waitForExistence(timeout: 10))
    let home = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
    home.name = "Three modes"
    home.lifetime = .keepAlways
    add(home)
    closest.tap()
    app.buttons["previewMode"].tap()
    let web = app.webViews.firstMatch
    let hit = web.buttons["Hit shot"]
    XCTAssertTrue(hit.waitForExistence(timeout: 30))
    XCTAssertTrue(web.buttons["Record swing"].exists)
    let pin = web.descendants(matching: .any)["175 yards"]
    XCTAssertTrue(pin.waitForExistence(timeout: 5))
    pin.tap()
    let tee = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
    tee.name = "Closest tee"
    tee.lifetime = .keepAlways
    add(tee)
    hit.tap()
    let best = web.staticTexts.containing(NSPredicate(format: "label CONTAINS 'New best'"))
      .firstMatch
    XCTAssertTrue(best.waitForExistence(timeout: 18))
    // Preserve the actual first-contact distance through a save and relaunch.
    let score = web.staticTexts["3.9 ft"]
    XCTAssertTrue(score.waitForExistence(timeout: 6))
    let shot = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
    shot.name = "Closest shot"
    shot.lifetime = .keepAlways
    add(shot)
    app.buttons["roundMenu"].tap()
    app.buttons["Save & exit"].tap()
    XCTAssertTrue(app.buttons["sessions"].waitForExistence(timeout: 8))
    app.terminate()
    app.launch()
    app.buttons["resumeLast"].tap()
    app.buttons["previewMode"].tap()
    XCTAssertTrue(hit.waitForExistence(timeout: 25))
    XCTAssertTrue(score.waitForExistence(timeout: 6))
    app.buttons["roundMenu"].tap()
    app.buttons["Review shots"].tap()
    XCTAssertTrue(app.descendants(matching: .any)["pinWinner"].waitForExistence(timeout: 6))
    let history = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
    history.name = "Closest history"
    history.lifetime = .keepAlways
    add(history)
    app.buttons["pinWinner"].tap()
    let video = app.buttons["watchVideo"]
    XCTAssertTrue(video.waitForExistence(timeout: 6))
    let playable = expectation(for: NSPredicate(format: "enabled == true"), evaluatedWith: video)
    wait(for: [playable], timeout: 12)
    XCTAssertTrue(app.staticTexts["First landing on target green"].exists)
    XCTAssertFalse(app.staticTexts["Landed on fairway · Finished on fairway"].exists)
    video.tap()
    XCTAssertTrue(app.buttons["closeVideo"].waitForExistence(timeout: 8))
  }

  func testOfflineCourse() {
    let app = XCUIApplication()
    app.launchArguments.append("-exampleRecorder")
    app.launch()
    let course = app.buttons["course"]
    XCTAssertTrue(course.waitForExistence(timeout: 10))
    let home = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
    home.name = "Game modes"
    home.lifetime = .keepAlways
    add(home)
    openGame("course", in: app)
    app.buttons["previewMode"].tap()
    let web = app.webViews.firstMatch
    let hit = web.buttons["Hit shot"]
    guard hit.waitForExistence(timeout: 30) else {
      XCTFail("Course did not open. " + web.debugDescription)
      return
    }
    let enabled = expectation(for: NSPredicate(format: "enabled == true"), evaluatedWith: hit)
    wait(for: [enabled], timeout: 20)
    // WebKit can expose aria-pressed controls as switches or toggle buttons.
    let lighting = web.descendants(matching: .any)["Sunset lighting"]
    XCTAssertTrue(lighting.waitForExistence(timeout: 5))
    lighting.tap()
    lighting.tap()
    let tee = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
    tee.name = "Pebble tee"
    tee.lifetime = .keepAlways
    add(tee)
    hit.tap()
    // A preset writes its replay movie before the flight clock starts.
    let movieSaved = expectation(
      for: NSPredicate(format: "enabled == true"), evaluatedWith: app.buttons["roundMenu"])
    wait(for: [movieSaved], timeout: 60)
    sleep(2)
    capture("Pebble flight")
    XCTAssertTrue(web.buttons["Mulligan"].waitForExistence(timeout: 20))
    let landing = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
    landing.name = "Pebble landing"
    landing.lifetime = .keepAlways
    add(landing)
    web.buttons["Mulligan"].tap()
    XCTAssertTrue(hit.waitForExistence(timeout: 5))
    app.buttons["roundMenu"].tap()
    app.buttons["Save & exit"].tap()
    XCTAssertTrue(app.buttons["sessions"].waitForExistence(timeout: 8))
    app.terminate()
    app.launch()
    app.buttons["sessions"].tap()
    app.buttons.matching(identifier: "sessionRow").firstMatch.tap()
    let saved = app.buttons.matching(identifier: "sessionShot").firstMatch
    XCTAssertTrue(saved.waitForExistence(timeout: 5))
    saved.tap()
    XCTAssertTrue(app.buttons["watchVideo"].waitForExistence(timeout: 6))
    XCTAssertTrue(app.buttons["watchVideo"].isEnabled)
    app.buttons["save"].tap()
    app.buttons["resumeSession"].tap()
    app.buttons["previewMode"].tap()
    XCTAssertTrue(hit.waitForExistence(timeout: 25))
  }

  func testCarryHistory() {
    let app = XCUIApplication()
    app.launchArguments.append("-exampleRecorder")
    app.launch()
    app.buttons["range"].tap()
    app.buttons["previewMode"].tap()
    let web = app.webViews.firstMatch
    let hit = web.buttons["Hit shot"]
    XCTAssertTrue(hit.waitForExistence(timeout: 30))
    for attempt in 1...2 {
      if attempt == 2 {
        let slider = web.sliders["Power"]
        let start = slider.coordinate(withNormalizedOffset: CGVector(dx: 0.74, dy: 0.5))
        let end = slider.coordinate(withNormalizedOffset: CGVector(dx: 0.26, dy: 0.5))
        start.press(forDuration: 0.12, thenDragTo: end)
      }
      hit.tap()
      let speed = web.staticTexts.containing(NSPredicate(format: "label CONTAINS 'mph ball speed'"))
        .firstMatch
      guard speed.waitForExistence(timeout: 40) else {
        XCTFail("Missing ball speed after shot \(attempt). " + app.alerts.debugDescription)
        return
      }
      XCTAssertTrue(hit.isHittable)
      XCTAssertFalse(speed.frame.intersects(hit.frame))
    }
    app.buttons["roundMenu"].tap()
    app.buttons["Review shots"].tap()
    let chart = app.buttons["carryDisclosure"]
    XCTAssertTrue(chart.waitForExistence(timeout: 10))
    XCTAssertEqual(chart.value as? String, "Expanded")
    let firstBar = chart.coordinate(withNormalizedOffset: CGVector(dx: 0.28, dy: 1))
      .withOffset(CGVector(dx: 0, dy: 40))
    firstBar.tap()
    XCTAssertTrue(chart.label.contains("Shot #1"), chart.label)
    capture("Carry history")
    let secondBar = chart.coordinate(withNormalizedOffset: CGVector(dx: 0.76, dy: 1))
      .withOffset(CGVector(dx: 0, dy: 40))
    firstBar.press(forDuration: 0.1, thenDragTo: secondBar)
    XCTAssertTrue(chart.label.contains("Shot #2"), chart.label)
    chart.tap()
    XCTAssertEqual(chart.value as? String, "Collapsed")
    let shots = app.buttons.matching(identifier: "sessionShot")
    let list = app.collectionViews.firstMatch
    list.swipeUp()
    XCTAssertTrue(shots.firstMatch.waitForExistence(timeout: 5))
    XCTAssertEqual(shots.count, 2)
  }

  func testRangeHistory() {
    let app = XCUIApplication()
    app.launchArguments.append("-exampleRecorder")
    app.launch()
    app.buttons["range"].tap()
    app.buttons["previewMode"].tap()
    let web = app.webViews.firstMatch
    let hit = web.buttons["Hit shot"]
    XCTAssertTrue(hit.waitForExistence(timeout: 30))
    hit.tap()
    let menu = app.buttons["roundMenu"]
    let enabled = expectation(for: NSPredicate(format: "enabled == true"), evaluatedWith: menu)
    wait(for: [enabled], timeout: 20)
    menu.tap()
    app.buttons["Review shots"].tap()
    let shots = app.buttons.matching(identifier: "sessionShot")
    XCTAssertTrue(shots.firstMatch.waitForExistence(timeout: 10))
    XCTAssertEqual(shots.count, 1)
    shots.firstMatch.tap()
    let video = app.buttons["watchVideo"]
    XCTAssertTrue(video.waitForExistence(timeout: 6))
    XCTAssertTrue(video.isEnabled)
    video.tap()
    XCTAssertTrue(app.buttons["closeVideo"].waitForExistence(timeout: 6))
    app.buttons["closeVideo"].tap()
    app.buttons["save"].tap()
    app.buttons["Done"].tap()
    menu.tap()
    app.buttons["Finish session"].tap()
    XCTAssertTrue(app.buttons["sessions"].waitForExistence(timeout: 8))
    app.terminate()
    app.launch()
    app.buttons["sessions"].tap()
    app.buttons.matching(identifier: "sessionRow").firstMatch.tap()
    XCTAssertTrue(shots.firstMatch.waitForExistence(timeout: 6))
    XCTAssertEqual(shots.count, 1)
    XCTAssertFalse(app.buttons["resumeSession"].exists)
    openSavedCourseReplay(app)
    checkCourseReplay(app, name: "Finished range")
    XCTAssertEqual(shots.count, 1)
  }

  func testReplayAndSave() {
    let app = XCUIApplication()
    app.launchArguments.append("-exampleRecorder")
    app.launch()
    openRangeRecorder(app)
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
    anotherShot(app)
    let library = app.buttons["library"]
    let ready = expectation(for: NSPredicate(format: "hittable == true"), evaluatedWith: library)
    wait(for: [ready], timeout: 10)
    library.tap()
    XCTAssertTrue(app.navigationBars["Saved shots"].waitForExistence(timeout: 5))
    XCTAssertGreaterThan(
      app.buttons.matching(NSPredicate(format: "label CONTAINS[c] 'Synthetic replay'")).count, 0)
  }
}

extension RecorderTests {
  func testFoamAndOptical() {
    let app = XCUIApplication()
    app.launchArguments.append("-exampleRecorder")
    app.launch()
    openRangeRecorder(app)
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
    XCTAssertFalse(app.buttons["projectedFlight"].exists)
    app.buttons["save"].tap()
    anotherShot(app)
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
    anotherShot(app)
    let library = app.buttons["library"]
    let ready = expectation(for: NSPredicate(format: "hittable == true"), evaluatedWith: library)
    wait(for: [ready], timeout: 10)
    library.tap()
    let entry = app.buttons.matching(
      NSPredicate(
        format: "identifier == 'sessionShot' AND label CONTAINS 'Synthetic replay · Dotted foam'")
    ).firstMatch
    XCTAssertTrue(app.navigationBars["Saved shots"].waitForExistence(timeout: 10))
    let chart = app.buttons["carryDisclosure"]
    if chart.exists { chart.tap() }
    if !entry.exists || !entry.isHittable { app.collectionViews.firstMatch.swipeUp() }
    XCTAssertTrue(entry.waitForExistence(timeout: 5))
    entry.tap()
    XCTAssertTrue(app.buttons["save"].waitForExistence(timeout: 4))
  }
}

extension RecorderTests {
  func testSwingFirstRange() throws {
    let app = XCUIApplication()
    app.launchArguments.append("-exampleRecorder")
    app.launch()
    app.buttons["range"].tap()
    XCTAssertTrue(app.buttons["primary"].waitForExistence(timeout: 8))
    if app.staticTexts["Capture only · Example scoring retired"].exists || app.staticTexts["Capture only · 3D detector unavailable"].exists {
      throw XCTSkip("Requires the local camera model.")
    }
    XCTAssertFalse(app.webViews.firstMatch.exists)
    capture("Alignment")
    app.buttons["primary"].tap()
    let web = app.webViews.firstMatch
    XCTAssertTrue(web.waitForExistence(timeout: 10))
    XCTAssertFalse(web.buttons["Hit shot"].exists)
    XCTAssertTrue(app.buttons["nextExample"].waitForExistence(timeout: 35))
    XCTAssertTrue(
      web.staticTexts.containing(NSPredicate(format: "label CONTAINS 'yd carry'")).firstMatch
        .waitForExistence(timeout: 5))
    capture("Range result")
    app.buttons["roundMenu"].tap()
    app.buttons["Review shots"].tap()
    let row = app.buttons.matching(identifier: "sessionShot")
    XCTAssertTrue(row.firstMatch.waitForExistence(timeout: 6))
    XCTAssertEqual(row.count, 1)
    row.firstMatch.tap()
    XCTAssertTrue(app.buttons["watchVideo"].waitForExistence(timeout: 6))
    XCTAssertTrue(app.buttons["watchVideo"].isEnabled)
    capture("Shot metrics")
    app.buttons["watchVideo"].tap()
    XCTAssertTrue(app.buttons["toggleTracer"].waitForExistence(timeout: 6))
    capture("Swing replay")
  }
}

extension RecorderTests {
  func playExample(_ mode: String, example: String? = nil) throws -> XCUIApplication {
    let app = XCUIApplication()
    app.launchArguments.append("-exampleRecorder")
    app.launch()
    openGame(mode, in: app)
    XCTAssertTrue(app.buttons["primary"].waitForExistence(timeout: 8))
    if app.staticTexts["Capture only · Example scoring retired"].exists || app.staticTexts["Capture only · 3D detector unavailable"].exists {
      throw XCTSkip("Requires the local camera model.")
    }
    if let example {
      app.buttons["examples"].tap()
      let item = app.buttons[example]
      XCTAssertTrue(item.waitForExistence(timeout: 5))
      item.tap()
    }
    app.buttons["primary"].tap()
    XCTAssertTrue(app.webViews.firstMatch.waitForExistence(timeout: 12))
    return app
  }
  private func openSavedCourseReplay(_ app: XCUIApplication) {
    let button = app.buttons.matching(identifier: "savedCourseReplay").firstMatch
    XCTAssertTrue(button.waitForExistence(timeout: 6))
    if button.frame.maxY > app.frame.maxY - 20 { app.swipeUp() }
    button.tap()
    XCTAssertTrue(app.buttons["closeCourseReplay"].waitForExistence(timeout: 6))
  }

  private func checkCourseReplay(_ app: XCUIApplication, name: String) {
    let landing = app.buttons["Landing"]
    XCTAssertTrue(landing.waitForExistence(timeout: 18))
    XCTAssertFalse(app.buttons["Hit shot"].exists)
    landing.tap()
    XCTAssertTrue(app.sliders["Shot time"].waitForExistence(timeout: 4))
    let image = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
    image.name = name
    image.lifetime = .keepAlways
    add(image)
    app.buttons["Restart replay"].tap()
    let close = app.buttons["closeCourseReplay"]
    close.tap()
    let dismissed = expectation(for: NSPredicate(format: "exists == false"), evaluatedWith: close)
    wait(for: [dismissed], timeout: 8)
  }

  func testAutomaticCourse() throws {
    let app = try playExample("course")
    let web = app.webViews.firstMatch
    XCTAssertTrue(web.buttons["Mulligan"].waitForExistence(timeout: 40))
    XCTAssertFalse(web.buttons["Hit shot"].exists)
    app.buttons["roundMenu"].tap()
    app.buttons["Review shots"].tap()
    openSavedCourseReplay(app)
    checkCourseReplay(app, name: "Course landing")
    app.navigationBars["Saved shots"].buttons["Done"].tap()
    XCTAssertTrue(web.buttons["Mulligan"].waitForExistence(timeout: 5))
    web.buttons["Next shot"].tap()
    XCTAssertTrue(app.buttons["nextExample"].waitForExistence(timeout: 10))
  }
  func testAutomaticPin() throws {
    let app = try playExample("closest")
    XCTAssertTrue(app.buttons["nextExample"].waitForExistence(timeout: 40))
    let web = app.webViews.firstMatch
    XCTAssertFalse(web.buttons["Hit shot"].exists)
    XCTAssertTrue(
      web.staticTexts.containing(NSPredicate(format: "label CONTAINS 'ft to pin'")).firstMatch
        .waitForExistence(timeout: 5))
    app.buttons["roundMenu"].tap()
    app.buttons["Review shots"].tap()
    openSavedCourseReplay(app)
    checkCourseReplay(app, name: "Pin landing")
  }
  func testAutomaticHalfIron() throws { try verifyExampleShot("50% 6 iron") }
  func testAutomaticChip() throws { try verifyExampleShot("PW chip") }
  func testAutomaticOrangeFoam() throws { try verifyUnscoredFoam("Orange foam") }
  func testAutomaticYellowFoam() throws { try verifyUnscoredFoam("Yellow foam") }

  private func verifyUnscoredFoam(_ example: String) throws {
    // Short bundled samples have no complete pre-impact club track.
    let app = try playExample("range", example: example)
    XCTAssertTrue(app.buttons["nextExample"].waitForExistence(timeout: 40))
    XCTAssertTrue(app.buttons["nextExample"].label.contains("Unscored"))
    XCTAssertFalse(app.webViews.firstMatch.staticTexts.containing(
      NSPredicate(format: "label CONTAINS 'yd carry'")).firstMatch.exists)
  }

  private func verifyExampleShot(_ example: String) throws {
    let app = try playExample("range", example: example)
    XCTAssertTrue(app.buttons["nextExample"].waitForExistence(timeout: 40))
    let web = app.webViews.firstMatch
    XCTAssertFalse(web.buttons["Hit shot"].exists)
    XCTAssertTrue(
      web.staticTexts.containing(NSPredicate(format: "label CONTAINS 'yd carry'")).firstMatch
        .waitForExistence(timeout: 5))
  }

  func testAutomaticNoRead() throws {
    let app = try playExample("range", example: "Practice swing")
    XCTAssertTrue(app.buttons["nextExample"].waitForExistence(timeout: 30))
    XCTAssertFalse(
      app.webViews.firstMatch.staticTexts.containing(
        NSPredicate(format: "label CONTAINS 'yd carry'")
      ).firstMatch.exists)
    XCTAssertTrue(app.buttons["nextExample"].label.contains("No read"))
    app.buttons["replayLast"].tap()
    XCTAssertTrue(
      app.staticTexts["No reliable ball path"].waitForExistence(timeout: 6))
    XCTAssertTrue(app.staticTexts["replayClock"].exists)
    XCTAssertFalse(app.buttons["toggleTracer"].exists)
    XCTAssertFalse(app.buttons["replayFlight"].exists)
    XCTAssertFalse(app.buttons["videoCourseReplay"].exists)
  }

  func testTracerReplay() throws {
    let app = try playExample("range", example: "Orange foam")
    let replay = app.buttons["replayLast"]
    // Wait for the synthetic movie to finish launch analysis before testing
    // replay. Keep the actual playback and interaction deadlines below.
    XCTAssertTrue(replay.waitForExistence(timeout: 180))
    replay.tap()
    let tracer = app.buttons["toggleTracer"]
    XCTAssertTrue(tracer.waitForExistence(timeout: 6))
    XCTAssertEqual(tracer.value as? String, "On")
    tracer.tap()
    XCTAssertEqual(tracer.value as? String, "Off")
    tracer.tap()
    XCTAssertFalse(app.buttons["clubZoom"].exists, "Demo footage has no measured club")
    app.buttons["replaySpeed"].tap()
    app.buttons["1/32×"].tap()
    XCTAssertEqual(app.buttons["replaySpeed"].value as? String, "1/32×")
    app.buttons["impactReplay"].tap()
    let clock = app.staticTexts["replayClock"]
    let initialTime = clock.label
    let advancing = expectation(for: NSPredicate(format: "label != %@", initialTime), evaluatedWith: clock)
    wait(for: [advancing], timeout: 4)
    app.sliders["Replay time"].adjust(toNormalizedSliderPosition: 0.99)
    let image = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
    image.name = "Tracer replay"
    image.lifetime = .keepAlways
    add(image)
    XCTAssertFalse(app.buttons["replayFlight"].exists)
    XCTAssertFalse(app.buttons["videoCourseReplay"].exists)
    app.buttons["closeVideo"].tap()
    XCTAssertTrue(app.buttons["nextExample"].waitForExistence(timeout: 6))
    app.buttons["roundMenu"].tap()
    app.buttons["Review shots"].tap()
    let saved = app.buttons.matching(identifier: "sessionReplay")
    XCTAssertTrue(saved.firstMatch.waitForExistence(timeout: 6))
    XCTAssertEqual(saved.count, 1)
    saved.firstMatch.tap()
    XCTAssertTrue(tracer.waitForExistence(timeout: 6))
  }
}

extension RecorderTests {
  func testTrailRecoversBoxAndRetriesSecondMarkWithoutReenteringHeight() throws {
    #if targetEnvironment(simulator)
      let app = XCUIApplication()
      app.launchArguments.append("-legacyPlayFixture")
      app.launchArguments += ["-testEmptyZone", "-Dimple.trailLensFeet", "3"]
      app.launch()
      openGame("course", in: app)
      openGame("position.trail", in: app)
      openGame("setUpCamera", in: app)
      let frame = app.otherElements["setupFrame"]
      XCTAssertTrue(frame.waitForExistence(timeout: 8))
      let hint = app.staticTexts["trailSetupHint"]
      if hint.label.contains("Ball detector missing") { throw XCTSkip("Camera model unavailable.") }
      let start = app.buttons["primary"]
      func mark(_ x: CGFloat, _ y: CGFloat) {
        frame.coordinate(withNormalizedOffset: CGVector(dx: x, dy: y)).tap()
      }
      mark(0.50, 0.15)
      let recover = app.buttons["trailMoveBox"]
      guard recover.waitForExistence(timeout: 4) else {
        XCTFail("A high box should be recoverable before aiming. Got " + hint.label)
        return
      }
      XCTAssertFalse(start.exists)
      XCTAssertTrue(hint.label.contains("lower"), hint.label)
      recover.tap()
      openGame("trailQuickAim", in: app)
      mark(0.40, 0.945)
      mark(0.61, 0.12)
      XCTAssertFalse(start.exists)
      XCTAssertTrue(hint.label.contains("horizon"), hint.label)
      XCTAssertTrue(app.buttons["Undo"].exists)
      mark(0.665, 0.715)
      XCTAssertTrue(start.waitForExistence(timeout: 4), hint.label)
      XCTAssertTrue(start.isEnabled && start.isHittable)
      XCTAssertEqual(app.buttons["trailLensHeight"].label, "3 ft")
    #endif
  }

  func testStartWithEmptyZone() throws {
    #if targetEnvironment(simulator)
      let app = XCUIApplication()
      app.launchArguments.append("-legacyPlayFixture")
      app.launchArguments += ["-Dimple.trailLensFeet", "0"]
      app.launchArguments += ["-testEmptyZone", "-Dimple.trail.teeMM.8 iron", "unset"]
      app.launch()
      openGame("course", in: app)
      openGame("position.trail", in: app)
      openGame("setUpCamera", in: app)
      let next = app.buttons["primary"]
      XCTAssertTrue(app.buttons["trailLensHeight"].waitForExistence(timeout: 8))
      if app.staticTexts["trailSetupHint"].label.contains("Ball detector missing") {
        throw XCTSkip("Requires the local camera model.")
      }
      XCTAssertTrue(app.otherElements["setupFrame"].exists)
      XCTAssertTrue(app.segmentedControls["trailQuickBall"].exists)
      XCTAssertFalse(next.exists)
      let walls = app.descendants(matching: .any)["trailGroundGuide"].firstMatch
      XCTAssertTrue(walls.waitForExistence(timeout: 4))
      XCTAssertEqual(walls.value as? String, "Camera aim")
      capture("Live camera setup")
      app.buttons["trailLensHeight"].tap()
      let height = app.alerts.textFields.firstMatch
      XCTAssertTrue(height.waitForExistence(timeout: 3))
      let confirm = app.alerts.buttons["Set height"]
      XCTAssertFalse(confirm.isEnabled)
      height.typeText("62")
      XCTAssertFalse(confirm.isEnabled)
      height.typeText(XCUIKeyboardKey.delete.rawValue + XCUIKeyboardKey.delete.rawValue + "2.125")
      XCTAssertTrue(confirm.isEnabled)
      confirm.tap()
      let frame = app.otherElements["setupFrame"]
      XCTAssertTrue(frame.waitForExistence(timeout: 4))
      frame.coordinate(withNormalizedOffset: CGVector(dx: 0.81, dy: 0.79)).tap()
      XCTAssertFalse(next.exists)
      XCTAssertEqual(app.staticTexts["trailZoneStatus"].label, "No ball yet")
      capture("Empty zone")
      app.buttons["trailQuickAim"].tap()
      XCTAssertFalse(next.exists)
      frame.coordinate(withNormalizedOffset: CGVector(dx: 0.40, dy: 0.945)).tap()
      XCTAssertFalse(next.exists)
      frame.coordinate(withNormalizedOffset: CGVector(dx: 0.665, dy: 0.715)).tap()
      XCTAssertTrue(next.waitForExistence(timeout: 4))
      XCTAssertEqual(next.label, "Start round")
      XCTAssertTrue(next.isEnabled && next.isHittable)
      XCTAssertEqual(walls.value as? String, "Floor aim")
      capture("Aim without detection")
      next.tap()
      XCTAssertTrue(app.staticTexts["Place the ball inside the box"].waitForExistence(timeout: 30))
      XCTAssertFalse(app.staticTexts["Ready · swing now"].exists)
      XCTAssertTrue(app.buttons["saveLastSwing"].isHittable)
      capture("Waiting for first ball")
      chooseClub("8 iron", group: "Irons", using: "liveClub", in: app)
      XCTAssertTrue(app.staticTexts["Place the ball inside the box"].waitForExistence(timeout: 5))
      XCTAssertTrue(app.buttons["saveLastSwing"].isHittable)
      capture("Trail watching with 8 iron")
    #endif
  }

  func testTwoPointMatAim() throws {
    #if targetEnvironment(simulator)
      let app = XCUIApplication()
      app.launchArguments.append("-exampleRecorder")
      app.launch()
      app.buttons["range"].tap()
      if app.staticTexts["Capture only · Example scoring retired"].exists || app.staticTexts["Capture only · 3D detector unavailable"].exists {
        throw XCTSkip("Requires the local camera model.")
      }
      let reset = app.buttons["resetMatAim"]
      XCTAssertTrue(reset.waitForExistence(timeout: 8))
      reset.tap()
      let next = app.buttons["primary"]
      XCTAssertFalse(next.isEnabled)
      let frame = app.otherElements["setupFrame"]
      XCTAssertTrue(frame.exists)
      let near = frame.coordinate(withNormalizedOffset: CGVector(dx: 0.40, dy: 0.945))
      let far = frame.coordinate(withNormalizedOffset: CGVector(dx: 0.636, dy: 0.747))
      near.tap()
      XCTAssertFalse(next.isEnabled)
      far.tap()
      XCTAssertTrue(next.isEnabled)
      capture("Mat alignment")
      reset.tap()
      XCTAssertFalse(next.isEnabled)
      far.tap()
      near.tap()
      XCTAssertFalse(next.isEnabled)
      XCTAssertTrue(app.staticTexts["Place point 2 farther down the mat toward your target."].exists)
    #endif
  }

  func testGuidedSetupAndShotDelay() throws {
    #if targetEnvironment(simulator)
      let app = XCUIApplication()
      app.launchArguments.append("-exampleRecorder")
      app.launch()
      app.buttons["range"].tap()
      let next = app.buttons["primary"]
      XCTAssertTrue(next.waitForExistence(timeout: 8))
      app.buttons["Camera"].tap()
      XCTAssertTrue(app.staticTexts["Position your phone"].exists)
      capture("Camera step")
      next.tap()
      XCTAssertTrue(app.buttons["ballProfile"].exists)
      capture("Ball step")
      next.tap()
      let delay = app.buttons["shotDelay"]
      XCTAssertTrue(delay.waitForExistence(timeout: 4))
      if app.staticTexts["Capture only · Example scoring retired"].exists || app.staticTexts["Capture only · 3D detector unavailable"].exists {
        throw XCTSkip("Requires the local camera model.")
      }
      delay.tap()
      app.buttons["15 seconds"].tap()
      capture("Aim and delay")
      app.terminate()
      app.launch()
      app.buttons["range"].tap()
      XCTAssertTrue(delay.waitForExistence(timeout: 5))
      XCTAssertEqual(delay.value as? String, "15 s")
      next.tap()
      let play = app.buttons["playNow"]
      XCTAssertTrue(play.waitForExistence(timeout: 35))
      XCTAssertFalse(app.buttons["nextExample"].exists)
      capture("Shot countdown")
      play.tap()
      XCTAssertTrue(play.waitForNonExistence(timeout: 3))
      capture("Automatic flight")
      XCTAssertTrue(app.buttons["nextExample"].waitForExistence(timeout: 30))
      app.buttons["roundMenu"].tap()
      app.buttons["Shot delay · 15 s"].tap()
      let instant = app.buttons["Instant"]
      XCTAssertTrue(instant.waitForExistence(timeout: 5))
      XCTAssertTrue(app.buttons["20 seconds"].isHittable)
      capture("Round delay settings")
      instant.tap()
      XCTAssertTrue(instant.waitForNonExistence(timeout: 4))
      // Check the actual menu interaction. A second Unity window can make
      // XCTest report a false negative for the hittable predicate.
      app.buttons["roundMenu"].tap()
      XCTAssertTrue(app.buttons["Shot delay · Instant"].waitForExistence(timeout: 5))
      app.buttons["Review shots"].tap()
      XCTAssertTrue(app.buttons["sessionShot"].waitForExistence(timeout: 5))
      XCTAssertEqual(app.buttons.matching(identifier: "sessionShot").count, 1)
    #endif
  }
}
