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
    XCTAssertTrue(app.buttons["startChallenge"].waitForExistence(timeout: 6))
    XCTAssertTrue(app.staticTexts["7-iron challenge"].exists)
    snapshot("Progress sample")
    app.buttons["startChallenge"].tap()
    app.alerts.buttons["Cancel"].tap()
    app.buttons["play"].tap()
    XCTAssertTrue(app.buttons["range"].waitForExistence(timeout: 5))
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
