import XCTest

final class RecorderTests: XCTestCase {
  private func capture(_ name: String) {
    let image = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
    image.name = name
    image.lifetime = .keepAlways
    add(image)
  }

  #if targetEnvironment(simulator)
    func testPortraitAutoSetup() throws {
      let app = XCUIApplication()
      app.launch()
      let entry = app.buttons["range"]
      XCTAssertTrue(entry.waitForExistence(timeout: 10))
      XCTAssertLessThan(app.frame.width, app.frame.height)
      capture("Portrait home")
      entry.tap()
      XCTAssertTrue(app.buttons["cameraGuide"].waitForExistence(timeout: 6))
      XCTAssertEqual(app.buttons["cameraGuide"].label, "Range setup")
      XCTAssertFalse(app.segmentedControls.buttons["Angled · Landscape"].exists)
      capture("Range setup")
      let frame = app.buttons["frameFullSwing"]
      XCTAssertTrue(frame.waitForExistence(timeout: 5))
      let ball = app.segmentedControls["portraitBallType"]
      guard ball.waitForExistence(timeout: 3) else {
        throw XCTSkip("Optional portrait model assets required.")
      }
      let framing = app.segmentedControls["portraitFraming"]
      XCTAssertTrue(framing.buttons["Low guide"].isSelected)
      framing.buttons["Level guide"].tap()
      XCTAssertTrue(framing.buttons["Level guide"].isSelected)
      framing.buttons["Low guide"].tap()
      ball.buttons["Foam"].tap()
      let help = app.staticTexts.containing(
        NSPredicate(format: "label CONTAINS %@", "learns each foam ball")).firstMatch
      XCTAssertTrue(help.waitForExistence(timeout: 2))
      let setup = app.buttons["portraitSetupClub"]
      setup.tap()
      app.buttons["PW"].tap()
      XCTAssertTrue(setup.label.contains("PW"))
      XCTAssertTrue(setup.label.contains("Foam"))
      frame.tap()
      let start = app.buttons["startPortraitAuto"]
      if !start.waitForExistence(timeout: 4) {
        throw XCTSkip("Optional portrait model assets required.")
      }
      XCTAssertLessThan(app.frame.width, app.frame.height)
      XCTAssertFalse(start.isEnabled, "Select an area before starting.")
      XCTAssertTrue(app.buttons["recordFullSwing"].exists)
      capture("Portrait camera controls")
      app.buttons["portraitMode"].tap()
      for label in ["Capture only", "Closest to the Pin", "Play a Course", "Range"] {
        XCTAssertTrue(app.buttons[label].waitForExistence(timeout: 2), label)
      }
      app.buttons["Capture only"].tap()
      XCTAssertFalse(start.isEnabled)
      app.buttons["Done"].tap()
      XCTAssertTrue(entry.waitForExistence(timeout: 5))
      entry.tap()
      XCTAssertTrue(setup.waitForExistence(timeout: 5))
      XCTAssertTrue(ball.buttons["Foam"].isSelected)
      XCTAssertTrue(setup.label.contains("PW"))
      capture("Remembered ball and club")
    }

    func testPortraitHomeRoutes() throws {
      let app = XCUIApplication()
      app.launch()
      for (id, title) in [("course", "Play a Course"), ("closest", "Closest to the Pin"),
                          ("fullSwing", "Capture only"), ("clips", "Clips")] {
        let entry = app.buttons[id]
        XCTAssertTrue(entry.waitForExistence(timeout: 10), id)
        entry.tap()
        let guide = app.buttons["cameraGuide"]
        XCTAssertTrue(guide.waitForExistence(timeout: 8))
        XCTAssertEqual(guide.label, id == "clips" ? title : title + " setup")
        XCTAssertLessThan(app.frame.width, app.frame.height)
        if id == "clips" {
          XCTAssertTrue(app.buttons["Camera"].exists)
        } else {
          XCTAssertTrue(app.buttons["frameFullSwing"].exists)
          XCTAssertFalse(app.segmentedControls.buttons["Side · Portrait"].exists)
        }
        capture("Portrait " + title)
        app.buttons["Done"].tap()
      }
      app.buttons["sessions"].tap()
      XCTAssertTrue(app.navigationBars["Sessions"].waitForExistence(timeout: 6))
      XCTAssertLessThan(app.frame.width, app.frame.height)
      capture("Portrait sessions")
    }

    func testPortraitTools() throws {
      let app = XCUIApplication()
      app.launch()
      XCTAssertTrue(app.buttons["shotLab"].waitForExistence(timeout: 10))
      app.buttons["shotLab"].tap()
      XCTAssertTrue(app.buttons["switchPhysicsLab"].waitForExistence(timeout: 10))
      XCTAssertTrue(app.webViews.firstMatch.buttons["Play shot"].waitForExistence(timeout: 30))
      XCTAssertLessThan(app.frame.width, app.frame.height)
      capture("Portrait shot lab")
      app.buttons["switchPhysicsLab"].tap()
      XCTAssertTrue(app.staticTexts["Physics Lab"].waitForExistence(timeout: 8))
      app.buttons["closeLab"].tap()
      if app.buttons["tourRange"].waitForExistence(timeout: 4) {
        app.buttons["tourRange"].tap()
        XCTAssertTrue(app.buttons["closeTour"].waitForExistence(timeout: 30))
        XCTAssertLessThan(app.frame.width, app.frame.height)
        capture("Portrait tour")
        app.buttons["closeTour"].tap()
      }
    }

    func testOptionalPortraitCourseAndPin() throws {
      for (id, name) in [("course", "Play a Course"), ("closest", "Closest to the Pin")] {
        let app = XCUIApplication()
        app.launchArguments += ["-portraitAutoReplay", "selected", "-SwingScope.shotDisplayDelay", "0"]
        app.launch()
        XCTAssertTrue(app.buttons[id].waitForExistence(timeout: 10))
        app.buttons[id].tap()
        guard app.staticTexts["portraitWatchStatus"].waitForExistence(timeout: 12) else {
          throw XCTSkip("Provision the portrait kit and a synthetic 7 iron full swing.")
        }
        XCTAssertTrue(app.staticTexts[name].exists)
        XCTAssertLessThan(app.frame.width, app.frame.height)
        XCTAssertTrue(app.staticTexts["Auto · 1 saved · 1 read"].waitForExistence(timeout: 75))
        capture("Portrait flight " + id)
        if id == "closest" {
          let page = app.webViews.firstMatch
          let expand = page.buttons["Expand map"]
          XCTAssertTrue(expand.waitForExistence(timeout: 8))
          XCTAssertLessThan(expand.frame.width, app.frame.width * 0.3)
          let aim = page.buttons["Aim left"]
          XCTAssertTrue(aim.waitForExistence(timeout: 25))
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
        let end = app.buttons["End"]
        let ready = expectation(for: NSPredicate(format: "enabled == true"), evaluatedWith: end)
        wait(for: [ready], timeout: 25)
        end.tap()
        app.buttons["End session"].tap()
        XCTAssertTrue(app.buttons["startPortraitAuto"].waitForExistence(timeout: 8))
        app.terminate()
      }
    }

    func testOptionalPortraitTwoMarkOutline() throws {
      let app = XCUIApplication()
      app.launchArguments += ["-openFullSwing", "-openTrailArm", "-portraitZoneFixture"]
      app.launch()
      let area = app.descendants(matching: .any)["portraitZone"].firstMatch
      guard area.waitForExistence(timeout: 10) else {
        throw XCTSkip("Provision the portrait kit and a synthetic 7 iron full swing.")
      }
      app.buttons["cameraGuide"].tap()
      app.segmentedControls.buttons["Two marks"].tap()
      app.buttons["frameFullSwing"].tap()
      let outline = app.descendants(matching: .any)["portraitStanceGuide"].firstMatch
      XCTAssertTrue(outline.waitForExistence(timeout: 4))
      capture("Two marks outline")
      let start = app.buttons["startPortraitAuto"]
      XCTAssertFalse(start.isEnabled)
      // The outline is transparent to the tap that marks the actual ball.
      outline.coordinate(withNormalizedOffset: CGVector(dx: 0.735, dy: 0.70)).tap()
      XCTAssertFalse(outline.exists)
      app.buttons["Clear marks"].tap()
      XCTAssertTrue(outline.waitForExistence(timeout: 3))
      XCTAssertFalse(start.isEnabled)
    }

    func testOptionalPortraitHittingZone() throws {
      let app = XCUIApplication()
      app.launchArguments += [
        "-openFullSwing", "-openTrailArm", "-portraitZoneFixture", "-SwingScope.shotDisplayDelay", "0",
      ]
      app.launch()
      let area = app.descendants(matching: .any)["portraitZone"].firstMatch
      guard area.waitForExistence(timeout: 10) else {
        throw XCTSkip("Provision the portrait kit and a synthetic 7 iron full swing.")
      }
      // The preview can exist during the transition from the landscape menu.
      // Wait for the actual portrait layout before translating tap coordinates.
      let upright = expectation(
        for: NSPredicate { _, _ in
          app.frame.height > app.frame.width && area.frame.width > app.frame.width * 0.5
        }, evaluatedWith: app)
      wait(for: [upright], timeout: 10)
      let auto = app.buttons["startPortraitAuto"]
      XCTAssertFalse(auto.isEnabled)
      let hint = app.staticTexts["portraitStanceHint"]
      XCTAssertTrue(hint.waitForExistence(timeout: 4))
      let outline = app.descendants(matching: .any)["portraitStanceGuide"].firstMatch
      XCTAssertTrue(outline.waitForExistence(timeout: 4))
      let lane = app.descendants(matching: .any)["portraitAimLane"].firstMatch
      XCTAssertTrue(lane.waitForExistence(timeout: 4))
      XCTAssertEqual(lane.value as? String, "Camera aim")
      capture("Portrait stance outline")
      // Tap through the ring, then clear and drag a zone away from it.
      area.coordinate(withNormalizedOffset: CGVector(dx: 0.718, dy: 0.86)).tap()
      XCTAssertTrue(outline.waitForNonExistence(timeout: 4))
      XCTAssertTrue(auto.isEnabled)
      XCTAssertTrue(hint.label.contains("Zone center"))
      XCTAssertTrue(app.staticTexts.containing(
        NSPredicate(format: "label CONTAINS %@", "use Mark aim")).firstMatch.exists)
      app.buttons["clearPortraitZone"].tap()
      XCTAssertFalse(auto.isEnabled)
      XCTAssertTrue(outline.waitForExistence(timeout: 3))
      let a = area.coordinate(withNormalizedOffset: CGVector(dx: 0.59, dy: 0.62))
      let b = area.coordinate(withNormalizedOffset: CGVector(dx: 0.86, dy: 0.78))
      a.press(forDuration: 0.2, thenDragTo: b)
      XCTAssertTrue(auto.isEnabled)
      XCTAssertFalse(outline.exists)
      let aim = app.buttons["markPortraitAim"]
      aim.tap()
      XCTAssertFalse(lane.exists)
      XCTAssertFalse(outline.exists)
      XCTAssertFalse(auto.isEnabled)
      area.coordinate(withNormalizedOffset: CGVector(dx: 0.55, dy: 0.80)).tap()
      XCTAssertFalse(auto.isEnabled)
      area.coordinate(withNormalizedOffset: CGVector(dx: 0.55, dy: 0.68)).tap()
      XCTAssertTrue(auto.isEnabled)
      XCTAssertEqual(aim.label, "Clear aim")
      XCTAssertTrue(lane.waitForExistence(timeout: 3))
      XCTAssertEqual(lane.value as? String, "Floor aim")
      capture("Portrait floor aim")
      aim.tap()
      XCTAssertEqual(lane.value as? String, "Camera aim")
      XCTAssertEqual(aim.label, "Mark aim")
      capture("Portrait zone selected")
      auto.tap()
      XCTAssertTrue(app.staticTexts["portraitWatchStatus"].waitForExistence(timeout: 8))
      XCTAssertTrue(app.staticTexts["Auto · 1 saved · 1 read"].waitForExistence(timeout: 45))
      XCTAssertTrue(app.buttons["portraitLiveClub"].exists)
      capture("Portrait zone flight")
      XCTAssertTrue(app.buttons["Setup"].exists)
      let end = app.buttons["End"]
      let ready = expectation(for: NSPredicate(format: "enabled == true"), evaluatedWith: end)
      wait(for: [ready], timeout: 15)
      end.tap()
      app.buttons["End session"].tap()
      XCTAssertTrue(auto.waitForExistence(timeout: 8))
      XCTAssertTrue(auto.isEnabled)
    }

    func testOptionalPortraitAutoRange() throws {
      let app = XCUIApplication()
      app.launchArguments += [
        "-portraitAutoReplay", "selected",
        "-SwingScope.shotDisplayDelay", "0",
      ]
      app.launch()
      XCTAssertTrue(app.buttons["range"].waitForExistence(timeout: 10))
      app.buttons["range"].tap()
      let watch = app.staticTexts["portraitWatchStatus"]
      guard watch.waitForExistence(timeout: 9) else {
        throw XCTSkip("Provision the portrait kit and a synthetic 7 iron full swing.")
      }
      XCTAssertTrue(app.staticTexts["Auto · 1 saved · 1 read"].waitForExistence(timeout: 75))
      XCTAssertTrue(app.staticTexts["Range"].exists)
      XCTAssertTrue(app.buttons["Setup"].exists)
      capture("Automatic range shot")
      let page = app.webViews.firstMatch
      let expand = page.buttons["Expand map"]
      XCTAssertTrue(page.buttons["Aim left"].waitForExistence(timeout: 25))
      XCTAssertLessThan(expand.frame.width, app.frame.width * 0.3)
      expand.tap()
      XCTAssertTrue(page.buttons["Close map"].waitForExistence(timeout: 4))
      page.coordinate(withNormalizedOffset: CGVector(dx: 0.55, dy: 0.35)).tap()
      XCTAssertTrue(expand.waitForExistence(timeout: 4))
      capture("Portrait range aim")
      let end = app.buttons["End"]
      let ready = expectation(for: NSPredicate(format: "enabled == true"), evaluatedWith: end)
      wait(for: [ready], timeout: 15)
      end.tap()
      app.buttons["End session"].tap()
      XCTAssertTrue(app.buttons["startPortraitAuto"].waitForExistence(timeout: 8))
      XCTAssertFalse(watch.exists)

      app.buttons["cameraClips"].tap()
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

    func testOptionalSavedPortraitReplay() throws {
      let app = XCUIApplication()
      app.launch()
      app.buttons["clips"].tap()
      let play = app.buttons["Play swing"].firstMatch
      guard play.waitForExistence(timeout: 5) else { throw XCTSkip("Requires an analyzed portrait clip.") }
      play.tap()
      guard app.buttons["inspectFace"].waitForExistence(timeout: 12) else {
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

    func testPortraitClubSelection() {
      let app = XCUIApplication()
      app.launchArguments += ["-testClubSelection", "-SwingScope.liveClub", "7 iron"]
      app.launch()
      let picker = app.buttons["liveClub"]
      XCTAssertTrue(picker.waitForExistence(timeout: 8))
      XCTAssertLessThan(app.frame.width, app.frame.height)
      XCTAssertEqual(picker.value as? String, "7 iron")
      for name in ["9 iron", "8 iron", "7 iron"] {
        picker.tap()
        let irons = app.segmentedControls.buttons["Irons"]
        XCTAssertTrue(irons.waitForExistence(timeout: 3))
        XCTAssertTrue(app.buttons["7 iron"].waitForExistence(timeout: 3))
        for number in 2...9 {
          let option = app.buttons["\(number) iron"]
          XCTAssertTrue(option.waitForExistence(timeout: 2))
          XCTAssertTrue(option.isHittable)
        }
        app.buttons[name].tap()
        XCTAssertTrue(irons.waitForNonExistence(timeout: 3))
        XCTAssertEqual(picker.value as? String, name)
      }
      picker.tap()
      app.segmentedControls.buttons["Woods"].tap()
      app.buttons["Driver"].tap()
      let tee = app.steppers["teeStepper"]
      XCTAssertTrue(tee.waitForExistence(timeout: 3))
      tee.buttons["teeStepper-Increment"].tap()
      app.buttons["Apply"].tap()
      XCTAssertTrue(tee.waitForNonExistence(timeout: 3))
      XCTAssertEqual(picker.value as? String, "Driver, tee 1 mm")
      picker.tap()
      XCTAssertTrue(app.buttons["Driver"].waitForExistence(timeout: 3))
      app.buttons["Clear club"].tap()
      app.buttons["Ball on mat · 0 mm"].tap()
      XCTAssertTrue(app.buttons["Clear club"].waitForNonExistence(timeout: 3))
      XCTAssertEqual(picker.value as? String, "No club")
    }
  #endif

  // Walk through the same Metal view as it moves from Tour to the lab and live game.
  // Opt in only with the simulator engine installed, never write test rounds to a phone.
  func testEmbeddedDisplay() throws {
    #if targetEnvironment(simulator)
      let app = XCUIApplication()
      app.launchArguments.append("-exampleRecorder")
      app.launch()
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
        let button = app.buttons[mode]
        XCTAssertTrue(button.waitForExistence(timeout: 10))
        button.tap()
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
      XCTAssertTrue(tour.waitForExistence(timeout: 10))
    #endif
  }

  func testShotLab() {
    let app = XCUIApplication()
    app.launchArguments.append("-exampleRecorder")
    app.launch()
    let lab = app.buttons["shotLab"]
    XCTAssertTrue(lab.waitForExistence(timeout: 10))
    let hasSession = app.buttons["resumeLast"].exists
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
    course.tap()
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
    if app.staticTexts["Capture only · BallNet unavailable"].exists {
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
    app.buttons[mode].tap()
    XCTAssertTrue(app.buttons["primary"].waitForExistence(timeout: 8))
    if app.staticTexts["Capture only · BallNet unavailable"].exists {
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
      app.staticTexts["No reliable ball path · video only"].waitForExistence(timeout: 6))
    XCTAssertFalse(app.buttons["toggleTracer"].exists)
    XCTAssertFalse(app.buttons["replayFlight"].exists)
    XCTAssertFalse(app.buttons["videoCourseReplay"].exists)
  }

  func testTracerReplay() throws {
    let app = try playExample("range", example: "Orange foam")
    let replay = app.buttons["replayLast"]
    XCTAssertTrue(replay.waitForExistence(timeout: 45))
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
  func testStartWithEmptyZone() throws {
    #if targetEnvironment(simulator)
      let app = XCUIApplication()
      app.launchArguments.append("-exampleRecorder")
      app.launchArguments.append("-testEmptyZone")
      app.launch()
      app.buttons["range"].tap()
      let next = app.buttons["primary"]
      XCTAssertTrue(next.waitForExistence(timeout: 8))
      if app.staticTexts["Capture only · BallNet unavailable"].exists {
        throw XCTSkip("Requires the local camera model.")
      }
      XCTAssertFalse(app.buttons["Zone"].isEnabled)
      XCTAssertFalse(app.buttons["Aim"].isEnabled)
      capture("Live camera setup")
      next.tap()
      let height = app.alerts.textFields.firstMatch
      XCTAssertTrue(height.waitForExistence(timeout: 3))
      let confirm = app.alerts.buttons["Set ball zone"]
      XCTAssertFalse(confirm.isEnabled)
      height.typeText("6")
      XCTAssertFalse(confirm.isEnabled)
      height.typeText("5")
      XCTAssertTrue(confirm.isEnabled)
      confirm.tap()
      let frame = app.otherElements["setupFrame"]
      XCTAssertTrue(frame.waitForExistence(timeout: 4))
      frame.coordinate(withNormalizedOffset: CGVector(dx: 0.81, dy: 0.79)).tap()
      XCTAssertFalse(app.buttons["Aim"].isEnabled)
      XCTAssertTrue(next.isEnabled)
      capture("Empty zone")
      next.tap()
      XCTAssertFalse(next.isEnabled)
      frame.coordinate(withNormalizedOffset: CGVector(dx: 0.40, dy: 0.945)).tap()
      XCTAssertFalse(next.isEnabled)
      frame.coordinate(withNormalizedOffset: CGVector(dx: 0.665, dy: 0.715)).tap()
      XCTAssertTrue(next.isEnabled)
      capture("Aim without detection")
      next.tap()
      XCTAssertTrue(app.staticTexts["Place the ball inside the square"].waitForExistence(timeout: 30))
      XCTAssertFalse(app.staticTexts["Ready · swing now"].exists)
      XCTAssertTrue(app.buttons["saveLastSwing"].isHittable)
      capture("Waiting for first ball")
    #endif
  }

  func testTwoPointMatAim() throws {
    #if targetEnvironment(simulator)
      let app = XCUIApplication()
      app.launchArguments.append("-exampleRecorder")
      app.launch()
      app.buttons["range"].tap()
      if app.staticTexts["Capture only · BallNet unavailable"].exists {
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
      if app.staticTexts["Capture only · BallNet unavailable"].exists {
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
