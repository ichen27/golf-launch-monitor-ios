import Foundation
import XCTest

@testable import SwingScope

final class ClubScannerTests: XCTestCase {
  private func mark(_ label: String, x: Double = 0.4) -> ClubMark {
    ClubMark(
      choices: ClubMark.candidates(label), box: CGRect(x: x, y: 0.4, width: 0.2, height: 0.2))
  }

  func testReadsExactBagLabelsAndDistinctClubFamilies() {
    for name in ClubBag.groups.flatMap(\.clubs) {
      XCTAssertEqual(ClubMark.candidates(name), [name])
    }
    for (stamp, name) in [
      (" 7i ", "7 iron"), ("7 W", "7 wood"), ("7H", "7 hybrid"), ("1W", "Driver"),
      ("pw", "PW"), ("Pitching Wedge", "PW"), ("SW 56", "SW 56°"), ("56º", "SW 56°"),
      ("50", "GW 50°"), ("62", "LW 62°"),
    ] {
      XCTAssertEqual(ClubMark.candidates(stamp), [name])
    }
  }

  func testRejectsUnknownUnsupportedAndPartialText() {
    for text in ["", "1", "1i", "2w", "3f", "SW 60°", "55", "66°", "P790", "7.0", "7 pin", "3W 7i"]
    {
      XCTAssertTrue(ClubMark.candidates(text).isEmpty, text)
    }
  }

  func testBareDigitsDoNotGuessFamilyOrOrientation() {
    XCTAssertEqual(ClubMark.candidates("7"), ["7 iron", "7 hybrid", "7 wood"])
    XCTAssertEqual(ClubMark.candidates("2"), ["2 iron", "2 hybrid"])
    XCTAssertEqual(ClubMark.candidates("6"), ClubMark.candidates("9"))
    XCTAssertEqual(ClubMark.candidates("6").count, 6)
    XCTAssertEqual(ClubMark.candidates("6i"), ["6 iron"])
    XCTAssertEqual(ClubMark.candidates("9i"), ["9 iron"])
  }

  func testRejectsTinyPeripheralOrTruncatedMarkings() {
    XCTAssertTrue(ClubMark.centered(mark("PW").box))
    XCTAssertFalse(ClubMark.centered(CGRect(x: 0.47, y: 0.48, width: 0.05, height: 0.025)))
    XCTAssertFalse(ClubMark.centered(CGRect(x: 0.02, y: 0.4, width: 0.6, height: 0.2)))
    XCTAssertFalse(ClubMark.centered(CGRect(x: 0.35, y: 0.06, width: 0.3, height: 0.2)))
  }

  func testStableViewsSelectOnceAndRearmAfterWithdrawal() {
    var scan = ClubScanEvidence()
    let iron = mark("7i")
    XCTAssertNil(scan.observe(iron, at: 0))
    XCTAssertNil(scan.observe(iron, at: 0.25))
    XCTAssertEqual(scan.observe(iron, at: 0.5), ["7 iron"])
    for t in [0.75, 1.0, 1.25] { XCTAssertNil(scan.observe(iron, at: t)) }
    XCTAssertNil(scan.observe(nil, at: 1.5))
    for t in [1.75, 2.0, 2.25] { XCTAssertNil(scan.observe(iron, at: t)) }
    XCTAssertNil(scan.observe(nil, at: 3.25))
    XCTAssertNil(scan.observe(iron, at: 3.5))
    XCTAssertNil(scan.observe(iron, at: 3.75))
    XCTAssertEqual(scan.observe(iron, at: 4), ["7 iron"])
  }

  func testClearMarkCanFollowAmbiguousDigitWithoutWaitingForTimeout() {
    var scan = ClubScanEvidence()
    let digit = mark("6")
    XCTAssertNil(scan.observe(digit, at: 0))
    XCTAssertNil(scan.observe(digit, at: 0.25))
    XCTAssertEqual(scan.observe(digit, at: 0.5), digit.choices)
    XCTAssertNil(scan.observe(mark("6i"), at: 0.75))
    XCTAssertNil(scan.observe(mark("6i"), at: 1))
    XCTAssertEqual(scan.observe(mark("6i"), at: 1.25), ["6 iron"])
  }

  func testConflictsMovementDroppedFramesAndStaleResultsResetOrDoNotVote() {
    var scan = ClubScanEvidence()
    let wedge = mark("SW")
    XCTAssertNil(scan.observe(wedge, at: 0))
    XCTAssertNil(scan.observe(wedge, at: 0.25))
    XCTAssertNil(scan.observe(mark("PW"), at: 0.5))
    XCTAssertNil(scan.observe(wedge, at: 0.75))
    XCTAssertNil(scan.observe(wedge, at: 1))
    XCTAssertNil(scan.observe(mark("SW", x: 0.25), at: 1.25))
    XCTAssertNil(scan.observe(wedge, at: 1.5))
    XCTAssertNil(scan.observe(wedge, at: 1.75))
    XCTAssertNil(scan.observe(wedge, at: 3.25))
    XCTAssertNil(scan.observe(wedge, at: 3))
    XCTAssertNil(scan.observe(wedge, at: .nan))
    XCTAssertNil(scan.observe(wedge, at: 3.5))
    XCTAssertEqual(scan.observe(wedge, at: 3.75), ["SW"])
  }
}
