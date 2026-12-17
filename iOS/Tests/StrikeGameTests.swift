import XCTest

@testable import SwingScope

final class StrikeGameTests: XCTestCase {
  private let launch = GameLaunch(speed: 101, loft: 23, direction: -2.5, spin: 6350, axis: 4.75)

  func testCommittedFrameSurvivesStopAndStaleFrameCannotEnterANewTurn() {
    let config = StrikeConfig()
    let first = config.snapshot().1
    XCTAssertTrue(config.noteFrame(revision: first, collecting: true, committed: false))
    XCTAssertFalse(config.beginEdit())
    XCTAssertTrue(config.noteFrame(revision: first, collecting: false, committed: true))
    config.set(nil)
    XCTAssertTrue(config.clubLocked)
    XCTAssertFalse(config.beginEdit())
    config.received()
    XCTAssertTrue(config.beginEdit())
    XCTAssertFalse(config.noteFrame(revision: first, collecting: false, committed: true))
    XCTAssertFalse(config.clubLocked)
    XCTAssertTrue(config.noteFrame(revision: config.snapshot().1, collecting: false, committed: true))
    XCTAssertFalse(config.noteFrame(revision: config.snapshot().1, collecting: false, committed: true))
  }

  @MainActor func testRejectedAttemptsKeepTheSameWatchUntilAValidLaunch() throws {
    let turn = StrikeGameTurn()
    let id = UUID()
    var replies = [[String: Any]]()
    turn.watch { value, error in
      XCTAssertNil(error)
      if let value = value as? [String: Any] { replies.append(value) }
    }
    let invalid = GameLaunch(speed: .nan, loft: 20, direction: 0, spin: 4500, axis: 0)
    let aero = RegulationFlight.flightProfile
    XCTAssertFalse(turn.submit(id: UUID(), club: "7 iron", launch: nil, coefficients: aero))
    XCTAssertFalse(turn.submit(id: UUID(), club: "7 iron", launch: invalid, coefficients: aero))
    XCTAssertFalse(turn.submit(id: id, club: "7 iron", launch: launch, coefficients: nil))
    XCTAssertTrue(turn.waiting)
    XCTAssertTrue(replies.isEmpty)
    XCTAssertTrue(turn.submit(id: id, club: "7 iron", launch: launch, coefficients: aero))
    XCTAssertFalse(turn.waiting)
    XCTAssertEqual(turn.flight, id)
    XCTAssertEqual(replies.count, 1)
    let payload = try XCTUnwrap(replies.first)
    XCTAssertEqual(payload["id"] as? String, id.uuidString)
    XCTAssertEqual(payload["club"] as? String, "7 iron")
    XCTAssertEqual(payload["speed"] as? Double, launch.speed)
    XCTAssertEqual(payload["loft"] as? Double, launch.loft)
    XCTAssertEqual(payload["direction"] as? Double, launch.direction)
    XCTAssertEqual(payload["spin"] as? Double, launch.spin)
    XCTAssertEqual(payload["axis"] as? Double, launch.axis)
    XCTAssertEqual(payload["aero"] as? [Double], aero)
  }

  @MainActor func testInterruptedSaveDefersDeliveryAndLandingExactlyOnce() {
    let turn = StrikeGameTurn()
    let id = UUID()
    var replies = 0
    turn.watch { _, _ in replies += 1 }
    turn.suspend(true)
    XCTAssertTrue(turn.submit(id: id, club: "Driver", launch: launch, coefficients: RegulationFlight.defaults))
    XCTAssertFalse(turn.waiting)
    XCTAssertNil(turn.landed())
    XCTAssertNil(turn.playbackWindow(duration: 9, saving: false, delay: 0))
    XCTAssertEqual(replies, 0)
    turn.suspend(false)
    turn.suspend(false)
    XCTAssertNil(turn.playbackWindow(duration: 9, saving: true, delay: 0))
    XCTAssertNil(turn.playbackWindow(duration: 9, saving: false, delay: 5))
    XCTAssertEqual(turn.playbackWindow(duration: 9, saving: false, delay: 0)?.seconds, 24)
    XCTAssertEqual(replies, 1)
    XCTAssertEqual(turn.landed(), id)
    XCTAssertNil(turn.landed())
    XCTAssertNil(turn.playbackWindow(duration: 9, saving: false, delay: 0))
    turn.watch { _, _ in replies += 1 }
    XCTAssertFalse(turn.submit(id: id, club: "Driver", launch: launch, coefficients: RegulationFlight.defaults))
    XCTAssertTrue(turn.waiting)
    XCTAssertTrue(turn.submit(id: UUID(), club: "Driver", launch: launch, coefficients: RegulationFlight.defaults))
    XCTAssertEqual(replies, 2)
  }

  @MainActor func testDuplicateWatchesAndLateCallbacksCannotStartAnotherFlight() {
    let turn = StrikeGameTurn()
    var cancelled = 0
    var rejected = 0
    turn.watch { value, error in
      XCTAssertTrue(value is NSNull)
      XCTAssertNil(error)
      cancelled += 1
    }
    let duplicate: GameReply = { value, error in
      XCTAssertNil(value)
      XCTAssertNotNil(error)
      rejected += 1
    }
    turn.watch(duplicate)
    XCTAssertEqual(rejected, 1)
    turn.suspend(true)
    XCTAssertTrue(turn.submit(id: UUID(), club: "Driver", launch: launch, coefficients: RegulationFlight.defaults))
    turn.close()
    turn.suspend(false)
    turn.close()
    turn.watch(duplicate)
    XCTAssertEqual(cancelled, 1)
    XCTAssertEqual(rejected, 2)
    XCTAssertFalse(turn.waiting)
    XCTAssertNil(turn.flight)
    XCTAssertFalse(turn.submit(id: UUID(), club: "Driver", launch: launch, coefficients: RegulationFlight.defaults))
  }
}
