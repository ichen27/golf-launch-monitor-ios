import XCTest

@testable import SwingScope

final class HandsFreeTests: XCTestCase {
  func testLaunchOnlyKeepsMeasuredSpeedAndDirectionWithoutInventingCarry() {
    let ball = Launch(mph: 84.4, elevation: 12, direction: -2.5, impactSeconds: 1, medianPixelError: 1)
    XCTAssertTrue(ball.partialSummary.contains("84 mph"))
    XCTAssertTrue(ball.partialCallout.text.contains("left"))
    XCTAssertTrue(ball.partialCallout.text.contains("Carry unavailable"))
    XCTAssertNotEqual(ball.partialCallout, .noRead)
  }

  func testEntirePackAndRounding() {
    let bag = ClubBag.groups.flatMap(\.clubs)
    XCTAssertEqual(Set(bag.compactMap { Callout.club($0)?.key }).count, 39)
    XCTAssertNil(Callout.club(""))
    XCTAssertNil(Callout.club("10 iron"))
    XCTAssertEqual(Callout.club("SW 56°")?.key, "club.56deg")
    XCTAssertEqual(Callout.club("3 wood")?.key, "club.3w")
    for yards in 1...400 {
      for offline in -100...100 {
        let keys = Callout.distance(carry: Double(yards), side: Double(offline)).map(\.key)
        let expected = [String(format: "carry.%03d", yards)]
        let side = (offline < 0 ? "left." : "right.") + String(format: "%03d", abs(offline))
        XCTAssertEqual(keys, offline == 0 ? expected : expected + [side])
      }
    }
    XCTAssertEqual(
      Callout.distance(carry: 154.5, side: -0.5).map(\.key), ["carry.155", "left.001"])
    XCTAssertEqual(Callout.distance(carry: 0.1, side: .nan).map(\.key), ["state.short"])
    XCTAssertEqual(Callout.distance(carry: 400.49, side: 100.5).map(\.key), ["carry.400"])
    for invalid in [-1, Double.infinity, -.infinity, .nan, 400.5] {
      XCTAssertTrue(Callout.distance(carry: invalid, side: 10).isEmpty)
    }
  }

  func testCallUsesFirstLandingAndRejectsExamplesAndMulligans() {
    func shot(_ source: GameStroke.Source) -> GameStroke {
      GameStroke(
        id: UUID(), source: source, hole: 1, stroke: 1, club: "7 iron",
        launch: GameLaunch(speed: 90, loft: 18, direction: 0, spin: 5000, axis: 0),
        aim: .pi / 2, wind: 0, bearing: 0, start: [10, 20], first: [19.144, 120], end: [2, 136],
        lie: "fairway", land: "fairway", penalty: false, putts: nil, picked: false, remaining: 2,
        carry: 91.44, total: 116, peak: 20, hang: 3, time: 4, trace: [])
    }
    var capture = shot(.capture)
    XCTAssertEqual(SpokenResult(capture)?.phrases.map(\.key), ["carry.100", "left.010"])
    capture.mulligan = true
    XCTAssertNil(SpokenResult(capture))
    for source in [GameStroke.Source.csv, .preset, .manual] {
      XCTAssertNil(SpokenResult(shot(source)))
    }
  }

  func testRedeliveryAndMissCannotReplaceLastGoodResult() throws {
    var history = ResultHistory()
    for _ in 0..<100 {
      let result = try XCTUnwrap(SpokenResult(id: UUID(), carry: 150, side: nil))
      XCTAssertTrue(history.accept(result, repeatable: true))
      XCTAssertFalse(history.accept(result, repeatable: true))
      XCTAssertTrue(history.accept(SpokenResult(id: UUID(), miss: .noRead), repeatable: false))
      XCTAssertEqual(history.last, result)
    }
  }

  @MainActor func testIronsRequireOptInAndNeverResolveSixVersusNine() {
    let labels = ClubMark.candidates("7")
    XCTAssertNil(HandsFree.inferredIron(labels, enabled: false))
    XCTAssertEqual(HandsFree.inferredIron(labels, enabled: true), "7 iron")
    for digit in ["6", "9"] {
      XCTAssertNil(HandsFree.inferredIron(ClubMark.candidates(digit), enabled: true))
    }
  }

  @MainActor func testTrailManualAndVoiceRestoreEachClubIndependently() throws {
    let name = UUID().uuidString
    let preferences = try XCTUnwrap(UserDefaults(suiteName: name))
    defer { preferences.removePersistentDomain(forName: name) }
    let session = Session()
    session.demo = false
    preferences.set(47, forKey: "Dimple.trailDriverTeeMM")
    XCTAssertEqual(ClubBag.TeeSetup.trail.height("Driver", defaults: preferences), 47)
    let bag = ClubBag.groups.flatMap(\.clubs)
    for (index, club) in bag.enumerated() {
      XCTAssertTrue(session.applyTee(index + 1, club: club, defaults: preferences))
      XCTAssertEqual(session.reference.club, club)
      let saved = try JSONDecoder().decode(Calibration.self, from: JSONEncoder().encode(session.calibration))
      XCTAssertEqual(saved.tee, Double(index + 1) / 1000, accuracy: 1e-9)
    }
    for (index, club) in bag.enumerated() {
      XCTAssertTrue(session.selectDetectedClub(club, defaults: preferences))
      XCTAssertEqual(session.calibration.tee, Double(index + 1) / 1000, accuracy: 1e-9)
    }
    session.applyTee(0, club: "Driver", defaults: preferences)
    session.applyTee(102, club: "PW 44°", defaults: preferences)
    session.selectClub("Driver", defaults: preferences)
    XCTAssertEqual(session.calibration.tee, 0)
    session.selectClub("PW 44°", defaults: preferences)
    XCTAssertEqual(session.calibration.tee, 0.102)
    XCTAssertFalse(session.applyTee(-1, club: "PW 44°", defaults: preferences))
    XCTAssertEqual(session.calibration.tee, 0.102)
    XCTAssertNil(ClubBag.TeeSetup.lead.saved("PW 44°", defaults: preferences))
  }

  @MainActor func testIndependentPreferencesAndCaptureLock() throws {
    let domain = UUID().uuidString
    let storage = try XCTUnwrap(UserDefaults(suiteName: domain))
    defer { storage.removePersistentDomain(forName: domain) }
    let options = HandsFreeOptions(defaults: storage)
    XCTAssertFalse(options.speak || options.scan || options.commands)
    options.speak = true
    options.scan = true
    options.speak = false
    let next = HandsFreeOptions(defaults: storage)
    XCTAssertTrue(next.scan)
    XCTAssertFalse(next.speak || next.commands)
    for active in [false, true] {
      for canSelect in [false, true] {
        let state = HandsFreeState(
          active: active, canSelect: canSelect, ready: false,
          speak: false, scan: true, commands: true)
        XCTAssertEqual(state.scanning, active && canSelect)
        XCTAssertEqual(state.listening, active && canSelect)
      }
    }
    let session = Session()
    session.demo = false
    session.applyTee(42, club: "Driver", defaults: storage)
    XCTAssertTrue(session.selectDetectedClub("7 iron", defaults: storage))
    XCTAssertEqual(session.calibration.tee, 0)
    XCTAssertTrue(session.selectDetectedClub("Driver", defaults: storage))
    XCTAssertEqual(session.calibration.tee, 0.042)
    session.phase = .processing
    XCTAssertFalse(session.selectDetectedClub("PW", defaults: storage))
    XCTAssertEqual(session.reference.club, "Driver")
    XCTAssertEqual(session.calibration.tee, 0.042)
  }
}
