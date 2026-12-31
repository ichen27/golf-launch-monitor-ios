import XCTest

final class GolferUITests: XCTestCase {
  func testPlayAndProgress() {
    continueAfterFailure = false
    let app = XCUIApplication()
    app.launchArguments.append("-practiceDashboardFixture")
    app.launch()
    XCTAssertTrue(app.staticTexts["Hello, Alex"].waitForExistence(timeout: 15))
    for id in ["range", "course", "closest", "shotLabMode", "resumeLast", "progress", "me"] {
      XCTAssertTrue(app.buttons[id].isHittable, id)
    }
    func snapshot(_ name: String) {
      let item = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
      item.name = name
      item.lifetime = .keepAlways
      add(item)
    }
    for mode in ["closest", "shotLabMode"] {
      XCTAssertLessThanOrEqual(app.buttons[mode].frame.maxY, app.buttons["play"].frame.minY, mode)
    }
    snapshot("Play sample")
    app.buttons["carryProgress"].tap()
    let consistency = app.buttons["progressConsistency"]
    XCTAssertTrue(consistency.waitForExistence(timeout: 6))
    XCTAssertTrue(app.buttons["progressHandicap"].exists)
    XCTAssertTrue(app.buttons["progressFlights"].exists)
    XCTAssertTrue(consistency.label.contains("14"))
    snapshot("Progress sample")
    consistency.tap()
    XCTAssertTrue(app.staticTexts["Latest 10"].waitForExistence(timeout: 5))
    app.buttons["Done"].tap()
    app.swipeUp()
    let goal = app.buttons["startChallenge"]
    XCTAssertTrue(goal.waitForExistence(timeout: 5))
    XCTAssertTrue(goal.label.contains("7-iron challenge"))
    app.swipeUp()
    XCTAssertTrue(app.buttons["progressCalendar"].isHittable)
    snapshot("Progress practice")
    goal.tap()
    app.alerts.buttons["Cancel"].tap()
    app.buttons["progressActivity"].tap()
    XCTAssertTrue(app.navigationBars["Practice history"].waitForExistence(timeout: 5))
    app.buttons["Done"].tap()
    app.buttons["distance-Driver"].tap()
    XCTAssertTrue(app.buttons["progressFlights"].waitForExistence(timeout: 5))
    XCTAssertTrue(app.buttons["progressFlights"].label.contains("246"))
    XCTAssertTrue(app.buttons["progressConsistency"].label.contains("241"))
    app.buttons["progressFlights"].tap()
    XCTAssertTrue(app.staticTexts["Recent shots with flight paths"].waitForExistence(timeout: 5))
    app.buttons["Done"].tap()
    app.buttons["dateWindow"].tap()
    app.buttons["Last 12 weeks"].tap()
    XCTAssertTrue(app.buttons["dateWindow"].label.contains("12"))
    app.buttons["play"].tap()
    XCTAssertTrue(app.buttons["range"].waitForExistence(timeout: 5))
    XCTAssertTrue(app.buttons["carryClub"].label.contains("Driver"))
  }

  func testProgressBeforeFiveShots() {
    continueAfterFailure = false
    let app = XCUIApplication()
    for scenario in ["-practiceEmpty", "-practiceThreeShots"] {
      app.launchArguments = ["-practiceDashboardFixture", scenario]
      app.launch()
      XCTAssertTrue(app.buttons["progress"].waitForExistence(timeout: 15))
      app.buttons["progress"].tap()
      if scenario == "-practiceEmpty" {
        XCTAssertTrue(app.buttons["firstPractice"].waitForExistence(timeout: 5))
        XCTAssertFalse(app.buttons["progressFlights"].exists)
      } else {
        XCTAssertTrue(app.staticTexts["2 more swings"].waitForExistence(timeout: 5))
        XCTAssertTrue(app.buttons["progressFlights"].exists)
      }
      XCTAssertFalse(app.buttons["startChallenge"].exists)
      XCTAssertFalse(app.buttons["progressConsistency"].exists)
      let image = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
      image.name = scenario
      image.lifetime = .keepAlways
      add(image)
      app.terminate()
    }
  }

  func testCreateEditBagAndSignIn() {
    continueAfterFailure = false
    let app = XCUIApplication()
    app.launch()
    func tap(_ button: String) {
      let control = app.buttons[button].firstMatch
      XCTAssertTrue(control.waitForExistence(timeout: 10), button)
      control.tap()
    }
    func fill(_ field: XCUIElement, _ text: String) {
      XCTAssertTrue(field.waitForExistence(timeout: 6))
      field.tap()
      field.typeText(text)
    }
    func capture(_ title: String) {
      let image = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
      image.name = title
      image.lifetime = .keepAlways
      add(image)
    }

    XCTAssertTrue(app.buttons["me"].waitForExistence(timeout: 10))
    capture("Home")
    tap("me")
    let create = app.buttons["createGolfer"]
    XCTAssertTrue(create.waitForExistence(timeout: 8))
    let name =
      ["Alex Reed", "Jamie Fox", "Morgan Park", "Blair Williams"].first {
        !app.buttons[$0].exists
      } ?? "Alex " + UUID().uuidString.prefix(5)
    if !create.isHittable { app.swipeUp() }
    capture("Guest")
    tap("createGolfer")
    XCTAssertTrue(app.textFields["golferName"].waitForExistence(timeout: 6))
    capture("Create account")
    fill(app.textFields["golferName"], name)
    fill(app.secureTextFields["golferPIN"], "047812")
    fill(app.secureTextFields["confirmPIN"], "047812")
    tap("saveGolfer")
    tap("editGolfer")
    fill(app.textFields["homeCourse"], "Cypress Cove")
    fill(app.textFields["handicap"], "12.4")
    tap("saveGolfer")
    tap("myBag")
    tap("Add PW")
    XCTAssertTrue(app.buttons["Remove PW"].waitForExistence(timeout: 5))
    capture("Bag")
    tap("saveBag")
    XCTAssertTrue(app.staticTexts["Cypress Cove"].waitForExistence(timeout: 5))
    capture("Profile")
    tap("myActivities")
    XCTAssertTrue(app.staticTexts["No sessions yet"].waitForExistence(timeout: 6))
    tap("play")
    XCTAssertTrue(app.staticTexts["homeHandicap"].waitForExistence(timeout: 6))
    XCTAssertEqual(app.staticTexts["homeHandicap"].label, "Self-reported handicap 12.4")
    capture("Signed-in Play")
    tap("me")
    XCTAssertTrue(app.buttons["signOut"].waitForExistence(timeout: 6))
    if !app.buttons["signOut"].isHittable { app.swipeUp() }
    tap("signOut")
    tap("Confirm sign out")
    XCTAssertTrue(create.waitForExistence(timeout: 6))
    app.terminate()
    app.launch()
    tap("me")
    tap(name)
    fill(app.secureTextFields["loginPIN"], "047812")
    tap("loginGolfer")
    XCTAssertTrue(app.staticTexts["12.4"].waitForExistence(timeout: 8))
    XCTAssertTrue(app.staticTexts["Cypress Cove"].exists)
    tap("editGolfer")
    XCTAssertTrue(app.textFields["homeCourse"].waitForExistence(timeout: 6))
    capture("Edit profile")
    tap("Cancel")
    tap("myBag")
    XCTAssertTrue(app.buttons["Remove PW"].waitForExistence(timeout: 5))
    tap("saveBag")
    tap("closeProfile")
    XCTAssertTrue(app.buttons["sessions"].waitForExistence(timeout: 6))
    let portrait = expectation(
      for: NSPredicate { _, _ in app.frame.width < app.frame.height }, evaluatedWith: app)
    wait(for: [portrait], timeout: 5)
  }
}
