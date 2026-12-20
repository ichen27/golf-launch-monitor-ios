import XCTest

@testable import SwingScope

final class PortraitDisplayTests: XCTestCase {
  func testViewPreferenceOverridesAutomaticChangesWithoutLosingMap() {
    for ready in [true, false] {
      XCTAssertFalse(
        PortraitSurface.camera.showsGame(
          followingBall: ready, inspectingMap: false, finished: false))
      XCTAssertTrue(
        PortraitSurface.game.showsGame(followingBall: ready, inspectingMap: false, finished: false))
      XCTAssertEqual(
        PortraitSurface.automatic.showsGame(
          followingBall: ready, inspectingMap: false, finished: false), ready)
      XCTAssertTrue(
        PortraitSurface.camera.showsGame(followingBall: ready, inspectingMap: true, finished: false)
      )
      XCTAssertTrue(
        PortraitSurface.camera.showsGame(followingBall: ready, inspectingMap: false, finished: true)
      )
    }
  }

  func testAutoOnlyLeavesGameAfterShotAndDecision() {
    func display(
      _ ready: Bool = false, loaded: Bool = true, shot: Bool = false, result: Bool = false,
      pending: Bool = false
    ) -> PortraitFocus {
      .resolve(
        available: loaded, ready: ready, inFlight: shot, result: result, awaitingChoice: pending)
    }
    XCTAssertEqual(display(true, loaded: false), .camera)
    XCTAssertEqual(display(true), .game)
    XCTAssertEqual(display(), .waitForBall)
    XCTAssertEqual(display(shot: true), .game)
    XCTAssertEqual(display(result: true), .game)
    XCTAssertEqual(display(pending: true), .game)
    XCTAssertEqual(display(), .waitForBall)
  }

  func testZoneMovesResizesAndKeepsMarkedHeading() {
    let size = CGSize(width: 540, height: 960)
    let line = PortraitTargetLine(nearRaw: Pixel(770, 300), farRaw: Pixel(610, 270))
    var box = PortraitZone.suggested(low: true)
    box.targetLine = line
    XCTAssertTrue(box.valid)
    let moved = box.adjusted(from: CGPoint(x: 384, y: 797), to: CGPoint(x: 304, y: 677), in: size)
    XCTAssertTrue(moved.valid)
    XCTAssertEqual(moved.targetLine, line)
    XCTAssertEqual(moved.minX, box.minX - 120)
    XCTAssertEqual(moved.minY, box.minY + 80)
    let rect = moved.displayed
    let corner = CGPoint(x: rect.minX * size.width, y: rect.minY * size.height)
    let resized = moved.adjusted(
      from: corner, to: CGPoint(x: corner.x + 80, y: corner.y + 80), in: size)
    XCTAssertTrue(resized.valid)
    XCTAssertEqual(resized.targetLine, line)
    XCTAssertEqual(resized.maxX, moved.maxX)
    XCTAssertEqual(resized.minY, moved.minY)
    XCTAssertEqual(resized.maxX - resized.minX + 1, 170)
    for x in [0, 540] {
      for y in [0, 960] {
        let edge = CGPoint(x: x, y: y)
        let tapped = resized.adjusted(from: edge, to: edge, in: size)
        XCTAssertTrue(tapped.valid)
        XCTAssertEqual(tapped.maxY - tapped.minY + 1, 170)
      }
    }
  }

  @MainActor func testReviewVideoStaysSeparateFromSwingFeedback() {
    let play = PortraitPlay(map: nil)
    let session = UUID()
    func review(_ number: Int) -> FullSwingClip {
      FullSwingClip(
        id: UUID(), requestedAt: Date(), club: "7 iron", mount: .portrait,
        capture: FlightMovie.format, viewpoint: .trailArm, lensCM: 90, teeMM: 0,
        alignment: nil, focalPixels: 1360, upRaw: [-1, 0, 0], configuredReadoutSeconds: nil,
        automatic: .init(session: session, sequence: number, detectedAt: Date(), reviewOnly: true))
    }
    let earlier = review(1)
    let later = review(2)
    play.receive(.armed)
    play.receive(.checking)
    play.receive(.review(earlier.id))
    XCTAssertFalse(play.checking)
    XCTAssertFalse(play.armed)
    XCTAssertNil(play.reservation)
    play.receive(.review(later.id))
    XCTAssertEqual(play.saving, 2)
    play.receive(.saved(later))
    play.receive(.saved(earlier))
    play.receive(.saved(later))
    play.analyzed(later, .failure(Issue("No trajectory")))
    XCTAssertEqual(play.lastReview?.id, later.id)
    XCTAssertEqual(play.count, 2)
    XCTAssertEqual(play.reads, 0)
    XCTAssertEqual(play.saving, 0)
    XCTAssertNil(play.latest)
    XCTAssertNil(play.lastKept)
    XCTAssertNil(play.missedID)
    XCTAssertTrue(play.feedback.isEmpty)
    XCTAssertEqual(play.keepStatus, "Video saved in Clips · No shot confirmed")

    let failed = UUID()
    play.receive(.review(failed))
    play.receive(.failed(failed, "No storage"))
    XCTAssertEqual(play.saving, 0)
    XCTAssertEqual(play.count, 2)
    XCTAssertNil(play.missedID)
    XCTAssertEqual(play.keepStatus, "Review video could not be saved · No storage")
    XCTAssertEqual(play.lastReview?.id, later.id)
  }

  @MainActor func testShotSaveFailureDoesNotAnnounceAMissedSwing() {
    let play = PortraitPlay()
    let setup = FullSwingClip(
      id: UUID(), requestedAt: Date(), club: "7 iron", mount: .portrait,
      capture: CaptureInfo(
        fps: 240, width: 1920, height: 1080, exposure: 0.001, iso: 200,
        camera: "Test camera", demo: false),
      viewpoint: .trailArm, lensCM: 90, teeMM: 0, alignment: nil, focalPixels: 1360,
      upRaw: [-1, 0, 0], configuredReadoutSeconds: nil)
    play.receive(.departure(setup.id))
    play.analyzed(setup, .failure(PortraitPlay.ShotSaveFailure(reason: "No storage")))
    XCTAssertNil(play.missedID)
    XCTAssertEqual(play.captureFailure, "No storage")
    XCTAssertEqual(play.reads, 0)
    play.receive(.armed)
    XCTAssertNil(play.captureFailure)
    play.analyzed(setup, .failure(Issue("No usable trajectory.")))
    XCTAssertEqual(play.missedID, setup.id)
    XCTAssertNil(play.captureFailure)
  }

  @MainActor func testInspectingPreservesWatchAndRequiresANewLock() throws {
    guard PortraitAnalysis.available else { throw XCTSkip("Optional portrait weights absent.") }
    let recorder = FullSwingRecorder(viewpoint: .trailArm)
    let options = GameOptions(targetYards: 125)
    let play = PortraitPlay(map: .closest, options: options)
    let setup = FullSwingClip(
      id: UUID(), requestedAt: Date(), club: "7 iron", mount: .portrait,
      capture: CaptureInfo(
        fps: 240, width: 1920, height: 1080, exposure: 0.001, iso: 200,
        camera: "Test camera", demo: false),
      viewpoint: .trailArm, lensCM: 90, teeMM: 0, alignment: nil, focalPixels: 1360,
      upRaw: [-1, 0, 0], configuredReadoutSeconds: nil)
    try play.start(setup, recorder: recorder, zone: .suggested(low: true))
    let round = try XCTUnwrap(play.session.round)
    defer {
      play.pause(recorder)
      try? FileManager.default.removeItem(
        at: RoundRecord.directory.appendingPathComponent(round.id.uuidString + ".json"))
    }
    XCTAssertEqual(round.options, options)
    var calls = 0
    play.watch { _, _ in calls += 1 }
    play.receive(.armed)
    play.inspecting = true
    XCTAssertFalse(play.canPlay)
    XCTAssertEqual(play.message, "Paused")
    play.receive(.checking)
    play.inspecting = false
    play.recheckBall(recorder)
    XCTAssertFalse(play.armed)
    play.receive(.departure(setup.id))
    XCTAssertNil(play.reservation)
    play.receive(.failed(setup.id, "No storage"))
    play.receive(.armed)
    XCTAssertNil(play.captureFailure)
    play.reviewing = true
    XCTAssertFalse(play.canPlay)
    play.receive(.armed)
    play.reviewing = false
    play.recheckBall(recorder)
    let stale = UUID()
    play.receive(.departure(stale))
    XCTAssertNil(play.reservation)
    play.receive(.failed(stale, "No storage"))
    XCTAssertTrue(play.pending)
    XCTAssertEqual(calls, 0)
    let next = UUID()
    play.receive(.armed)
    play.receive(.departure(next))
    XCTAssertEqual(play.reservation, next)
    XCTAssertFalse(play.canPlay)
  }
}
