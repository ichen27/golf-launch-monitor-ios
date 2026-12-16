import AVFoundation
import XCTest

@testable import SwingScope

final class PortraitAnalysisTests: XCTestCase {
  private func clip(
    club: String = "7 iron", readout: Double? = 0.0025, tee: Int = 0,
    view: FullSwingViewpoint = .trailArm
  ) throws -> FullSwingClip {
    let pitch = 3.0 * Double.pi / 180
    let up = V3(-cos(pitch), 0, -sin(pitch))
    // Independently project a ball and target 1.5 m apart in the upright preview.
    let marks = [
      Pixel(397.8596949 / 540, 678.8806755 / 960),
      Pixel(350.4357797 / 540, 595.5297019 / 960),
    ]
    let fix = try FullSwingAlignment(
      viewpoint: .trailArm, marks: marks, up: up,
      focal: 677.2727, lensCM: 90, teeMM: 0)
    return FullSwingClip(
      id: UUID(), requestedAt: Date(), club: club, mount: view.mount,
      capture: CaptureInfo(
        fps: 240, width: 1920, height: 1080, exposure: 0.001, iso: 200,
        camera: "Synthetic test", demo: false),
      viewpoint: view, lensCM: 90, teeMM: tee, alignment: fix, focalPixels: 1354.5454,
      upRaw: [up.x, up.y, up.z], configuredReadoutSeconds: readout)
  }

  func testPlacementGuideAndCorrectionsFollowSolverLimits() throws {
    let c = try clip()
    let hint = try XCTUnwrap(
      PortraitGeometry.guide(
        up: V3(c.upRaw), focal: c.focalPixels / 2, lensCM: 90, teeMM: 0))
    let fix = try XCTUnwrap(c.alignment)
    XCTAssertLessThan(FullSwingViewpoint.trailArm.rawPoint(hint.ball).distance(fix.ballRaw), 0.01)
    XCTAssertLessThan(FullSwingViewpoint.trailArm.rawPoint(hint.line).distance(fix.targetRaw), 0.01)
    XCTAssertNil(PortraitGeometry.guide(up: .zero, focal: 677, lensCM: 90, teeMM: 0))
    XCTAssertEqual(FullSwingViewpoint.trailArm.pitch, 3)
    XCTAssertNil(PortraitGeometry.tiltCorrection(V3(c.upRaw)))
    XCTAssertTrue(
      try XCTUnwrap(PortraitGeometry.tiltCorrection(V3(-1, 0, 0))).contains("3.0° down"))
    XCTAssertTrue(
      try XCTUnwrap(PortraitGeometry.tiltCorrection(V3(-0.995, 0, -0.1))).contains("° up"))
    XCTAssertTrue(
      try XCTUnwrap(PortraitGeometry.tiltCorrection(V3(-0.995, 0.1, 0))).contains("Side lean"))
    func correction(_ back: Double, _ across: Double, _ yaw: Double) -> String {
      PortraitGeometry.correction(height: 90, back: back, across: across, yaw: yaw) ?? ""
    }
    XCTAssertEqual(correction(2.5, -0.48, 0), "")
    XCTAssertTrue(correction(2, -0.48, 0).contains("50 cm farther back"))
    XCTAssertTrue(correction(3, -0.48, 0).contains("50 cm closer"))
    XCTAssertTrue(correction(2.5, -0.3, 0).contains("toward your feet"))
    XCTAssertTrue(correction(2.5, -0.7, 0).contains("toward the ball line"))
    XCTAssertTrue(correction(2.5, -0.48, 0.1).contains("left"))
    XCTAssertTrue(correction(2.5, -0.48, -0.1).contains("right"))
  }

  @MainActor func testBallOnlyCanRecordButCannotScore() throws {
    guard PortraitAnalysis.available else { throw XCTSkip("Optional portrait weights absent.") }
    let c = try clip()
    let take = FullSwingClip(
      id: UUID(), requestedAt: Date(), club: c.club, mount: c.mount,
      capture: c.capture, viewpoint: c.viewpoint, lensCM: c.lensCM, teeMM: c.teeMM,
      alignment: nil, focalPixels: c.focalPixels, upRaw: c.upRaw,
      configuredReadoutSeconds: c.configuredReadoutSeconds)
    let recorder = FullSwingRecorder(viewpoint: .trailArm)
    let play = PortraitPlay()
    let ball = try XCTUnwrap(c.alignment?.ballRaw)
    XCTAssertThrowsError(try play.start(take, recorder: recorder, ballOnly: ball))
    XCTAssertFalse(play.active)
    play.mode = .practice
    XCTAssertThrowsError(try play.start(take, recorder: recorder))
    try play.start(take, recorder: recorder, ballOnly: ball)
    defer { play.pause(recorder) }
    XCTAssertTrue(play.active)
    XCTAssertNil(play.session.round)
    play.receive(.departure(take.id))
    play.receive(.saved(take))
    XCTAssertNil(play.reservation)
    XCTAssertEqual(play.count, 1)
    XCTAssertEqual(play.reads, 0)
    XCTAssertTrue(play.feedback.contains("No target"))
  }

  func testTrailArmGeometryAndCameraChecks() throws {
    let g = try PortraitGeometry(clip())
    XCTAssertEqual(g.club, "7i")
    XCTAssertEqual(g.eye[0], -2.5, accuracy: 1e-5)
    XCTAssertEqual(g.eye[1], -0.48, accuracy: 1e-5)
    XCTAssertEqual(g.eye[2], 0.90, accuracy: 1e-5)
    XCTAssertEqual(g.matrix[0][1], 1, accuracy: 1e-5)
    XCTAssertEqual(g.offset, [76, 532])
    XCTAssertEqual(g.scan, 0.0025)
    XCTAssertEqual(try PortraitGeometry(clip(readout: nil)).scan, 0)
    XCTAssertThrowsError(try PortraitGeometry(clip(view: .rear)))
    XCTAssertThrowsError(try PortraitGeometry(clip(readout: -0.004)))
    XCTAssertThrowsError(try PortraitGeometry(clip(readout: 0.005)))
    XCTAssertThrowsError(try PortraitGeometry(clip(club: "Driver")))
    XCTAssertThrowsError(try PortraitGeometry(clip(club: "4 hybrid")))
    XCTAssertThrowsError(try PortraitGeometry(clip(tee: 10)))
    XCTAssertEqual(PortraitGeometry.clubKey("GW 50°"), "GW")
    XCTAssertNil(PortraitGeometry.clubKey("GW 52°"))
    var changed = try clip()
    changed.mountChanged = true
    XCTAssertThrowsError(try PortraitGeometry(changed))
  }

  func testImpactSearchRejectsWagglesAndSamplingGaps() throws {
    let ball = [UInt8](repeating: 220, count: 144)
    let mat = [UInt8](repeating: 38, count: 144)
    var images = [PortraitMovie.Patch](repeating: ball, count: 100)
    images[20] = mat
    XCTAssertEqual(PortraitMovie.departures(images), [])
    images[44] = [UInt8](repeating: 0, count: 144)
    for i in 50..<100 { images[i] = mat }
    let center = try XCTUnwrap(PortraitMovie.departures(images).first)
    XCTAssertLessThanOrEqual(abs(center - 50), 1)
    var times = (0..<100).map { Double($0) / 240 }
    XCTAssertEqual(try PortraitMovie.window(at: 50, times: times), 44..<60)
    times.remove(at: 53)
    XCTAssertThrowsError(try PortraitMovie.window(at: 50, times: times))
    XCTAssertThrowsError(try PortraitMovie.window(at: 3, times: times))
    XCTAssertThrowsError(try PortraitMovie.window(at: 98, times: times))
  }

  func testBadLaunchDoesNotProduceAProjection() throws {
    XCTAssertNil(try PortraitAnalysis.project([1, 2]))
    XCTAssertNil(try PortraitAnalysis.project([Double](repeating: -1, count: 12)))
  }

  @MainActor func testAutoGameReservesOnlyAnAwaitedSwingAndRetriesNoReads() throws {
    guard PortraitAnalysis.available else { throw XCTSkip("Optional portrait weights absent.") }
    let recorder = FullSwingRecorder(viewpoint: .trailArm)
    recorder.club = "7 iron"
    let play = PortraitPlay()
    let take = try clip()
    try play.start(take, recorder: recorder)
    let round = try XCTUnwrap(play.session.round)
    defer {
      play.pause(recorder)
      try? FileManager.default.removeItem(
        at: RoundRecord.directory.appendingPathComponent(round.id.uuidString + ".json"))
    }
    XCTAssertTrue(round.portrait == true)
    XCTAssertFalse(play.canPlay)
    play.receive(.departure(take.id))
    var callbacks = 0
    play.watch { data, error in
      callbacks += 1
      XCTAssertTrue(data is NSNull)
      XCTAssertNil(error)
    }
    XCTAssertNil(play.reservation)
    play.receive(.saved(take))
    XCTAssertEqual(play.count, 1)
    XCTAssertTrue(play.canPlay)
    let next = try clip()
    play.receive(.armed)
    XCTAssertEqual(play.message, "Ready to swing")
    play.receive(.departure(next.id))
    XCTAssertEqual(play.reservation, next.id)
    XCTAssertFalse(play.canPlay)
    play.receive(.saved(next))
    play.analyzed(next, .failure(Issue("Unclear track.")))
    XCTAssertNil(play.reservation)
    XCTAssertTrue(play.canPlay)
    XCTAssertEqual(play.count, 2)
    XCTAssertEqual(play.reads, 0)
    XCTAssertEqual(callbacks, 0)
    let missed = UUID()
    play.receive(.departure(missed))
    play.receive(.failed(missed, "disk full"))
    XCTAssertTrue(play.canPlay)
    XCTAssertEqual(play.count, 2)
    XCTAssertEqual(play.saving, 0)
    XCTAssertEqual(callbacks, 0)
    play.changeClub("Driver", recorder: recorder)
    XCTAssertEqual(recorder.club, "7 iron")
    play.changeClub("8 iron", recorder: recorder)
    XCTAssertEqual(recorder.club, "8 iron")
    play.pause(recorder)
    XCTAssertEqual(callbacks, 1)
    XCTAssertFalse(play.pending)
    XCTAssertFalse(play.active)
    XCTAssertEqual(PortraitPlay(resume: round).session.round?.id, round.id)
  }

  #if targetEnvironment(simulator)
    func testOptionalSyntheticMovies() async throws {
      let fixtures = FullSwingClip.recent().filter {
        $0.capture.camera == "Synthetic preview" && $0.automatic == nil
      }
      guard !fixtures.isEmpty && PortraitAnalysis.available else {
        throw XCTSkip("Optional private portrait movies and model assets not provisioned.")
      }
      for clip in fixtures {
        let result = try await PortraitAnalysis.analyze(clip)
        XCTAssertLessThanOrEqual(abs(result.frame - 480), 2)
        XCTAssertEqual(result.values.count, 12)
        XCTAssertNotNil(result.flight)
        XCTAssertFalse(result.manual)
        let manual = try await PortraitAnalysis.analyze(clip, at: result.frame)
        XCTAssertTrue(manual.manual)
        XCTAssertEqual(manual.values[0], result.values[0], accuracy: 0.01)
      }
    }
  #endif
}

extension PortraitAnalysisTests {
  func testZoneUsesDetectedCenterAndCameraHeadingAwayFromStation() throws {
    for (degrees, tee) in [(12.0, 35), (0.0, 0)] {
      let angle = degrees * Double.pi / 180
      let up = V3(-cos(angle), 0, -sin(angle))
      // Independently project a point 3.1 m ahead and 18 cm to camera right.
      func raw(depth: Double, level: Double) -> Pixel {
        let drop = 1.15 - level
        let scale = 680 / (depth * cos(angle) + drop * sin(angle))
        return Pixel(
          479.5 + scale * (drop * cos(angle) - depth * sin(angle)), 269.5 - scale * 0.18)
      }
      let ball = raw(depth: 3.1, level: radius + Double(tee) / 1000)
      let fix = try PortraitGeometry.zoneAlignment(
        ballRaw: ball, up: up, focal: 680, lensCM: 115, teeMM: tee)
      XCTAssertEqual(fix.ballRaw.distance(ball), 0, accuracy: 1e-7)
      XCTAssertEqual(fix.targetRaw.distance(raw(depth: 4.6, level: 0)), 0, accuracy: 1e-7)
      var take = FullSwingClip(
        id: UUID(), requestedAt: Date(), club: tee == 35 ? "Driver" : "7 iron", mount: .portrait,
        capture: try clip().capture, viewpoint: .trailArm, lensCM: 115, teeMM: tee,
        alignment: fix, focalPixels: 1360, upRaw: [up.x, up.y, up.z],
        configuredReadoutSeconds: 0.002)
      take.automatic = .init(session: UUID(), sequence: 1, detectedAt: Date(), ballRaw: ball)
      XCTAssertThrowsError(try PortraitGeometry(take))
      take.automatic?.zone = PortraitZone(minX: 535, maxX: 770, minY: 150, maxY: 300)
      let g = try PortraitGeometry(take)
      XCTAssertEqual(g.eye[0], -3.1, accuracy: 1e-7)
      XCTAssertEqual(g.eye[1], -0.18, accuracy: 1e-7)
      XCTAssertEqual(g.eye[2], 1.15, accuracy: 1e-7)
      XCTAssertEqual(g.matrix[2][1], 0, accuracy: 1e-7)
      XCTAssertEqual(g.address[0] + Double(g.offset[0]), 539 - ball.y, accuracy: 1e-7)
      XCTAssertEqual(g.address[1] + Double(g.offset[1]), ball.x, accuracy: 1e-7)
      take.automatic?.ballRaw = Pixel(ball.x + 1, ball.y)
      XCTAssertThrowsError(try PortraitGeometry(take))
      take.automatic?.ballRaw = ball
      take.automatic?.zone = PortraitZone(minX: 100, maxX: 340, minY: 150, maxY: 300)
      XCTAssertThrowsError(try PortraitGeometry(take))
    }
  }

  func testZoneRejectsInvalidPoseAndBall() throws {
    func solve(_ ball: Pixel, up: V3 = V3(-1, 0, 0), height: Int = 90) throws -> FullSwingAlignment
    {
      try PortraitGeometry.zoneAlignment(
        ballRaw: ball, up: up, focal: 680, lensCM: height, teeMM: 0)
    }
    let ball = Pixel(650, 200)
    XCTAssertThrowsError(try solve(ball, up: .zero))
    XCTAssertThrowsError(try solve(ball, up: V3(0, 1, 0)))
    XCTAssertThrowsError(try solve(ball, up: V3(-1, 0, .nan)))
    XCTAssertThrowsError(try solve(ball, height: 0))
    XCTAssertThrowsError(try solve(Pixel(450, 200)))
    XCTAssertThrowsError(try solve(Pixel(.nan, 200)))
    XCTAssertThrowsError(try solve(Pixel(650, -10)))
  }
}
