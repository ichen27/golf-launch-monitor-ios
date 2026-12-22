import CoreVideo
import simd
import SwiftUI
import XCTest
@testable import SwingScope

final class SwingReconstructionTests: XCTestCase {
  private func setup(aim: V3? = V3(1, 0, 0), ar: Bool = false, mapped: Bool = false) -> StereoCalibration {
    let f = StereoFrame(width: 1920, height: 1080, luma: [], fx: 920, fy: 920,
      cx: 959.5, cy: 539.5, pts: 0)
    let pair = StereoPair(main: f, ultra: f, rotation: matrix_identity_double3x3,
      translation: V3(0.017, 0, 0), up: V3(0, -1, 0))
    var trial = StereoTrial()
    trial.pairs = Array(repeating: .init(pair), count: 3)
    trial.floor = StereoFloorResult(heightMeters: 1, accepted: true, reason: "Consistent")
    trial.stillness = StereoHandoffResult(accepted: true)
    trial.handoff = StereoHandoffResult(accepted: true, usedReferenceIntrinsics: true)
    trial.configuredFPS = 240
    var cadence = StereoCadence()
    for i in 0...144 { cadence.append(Double(i) / 240) }
    trial.cadence = cadence
    trial.highSpeed = .init(f)
    if ar {
      trial.version = 9
      trial.ar = .init(heightMeters: 1, up: pair.up, scanPosition: "trail", reference: .init(f))
      trial.pairs = []
      trial.floor = nil
      trial.stillness = nil
      trial.switchSeconds = 1
      if mapped {
        // A 960 px AR lens and a nominal 910 px Main are independently
        // observed. The verified 920 px result should reproduce the baseline.
        trial.version = 10
        let ref = StereoFrame(width: 1920, height: 1440, luma: [], fx: 960, fy: 960,
          cx: 959.5, cy: 719.5, pts: 0)
        trial.ar = .init(heightMeters: 1, up: pair.up, scanPosition: "trail", reference: .init(ref))
        trial.highSpeed = .init(StereoFrame(width: 1920, height: 1080, luma: [], fx: 910, fy: 910,
          cx: 960, cy: 540, pts: 0.6))
        trial.handoff = StereoHandoffResult(accepted: true, texturedTiles: 24, matchedTiles: 19)
        trial.arMapping = .init(frameTimes: [0.45, 0.4875, 0.525, 0.5625, 0.6],
          fitTiles: 24, fitMatches: 18, scale: 920.0 / 960.0,
          frameMatches: [16, 17, 16, 18, 17], frameDriftPixels: [0.3, 0.4, 0.2, 0.3, 0.3])
      }
    }
    trial.checkGravity(pair.up)
    return StereoCalibration(trial: trial, position: .trail, manualHeightMeters: nil)
      .snapshot(up: V3(0, 1, 0), fps: 240, width: 1920, height: 1080)
      .withBall(pixel: Pixel(349.5, 269.5 + 200 * (1 - radius)),
        teeMeters: 0, radiusMeters: radius, forward: aim)
  }

  func testMatFrameRequiresAConsistentMountAndIndependentAim() throws {
    var mount = setup()
    let space = try XCTUnwrap(SwingSpace.verified(mount))
    XCTAssertLessThan(simd_distance(space.origin, V3(-0.65, -1, 2.3)), 1e-8)
    XCTAssertEqual(try XCTUnwrap(space.world(space.rest)).z, radius, accuracy: 1e-8)
    let offset = try XCTUnwrap(space.world(space.origin + V3(1, 2, -3)))
    XCTAssertLessThan(simd_distance(offset, V3(1, 3, 2)), 1e-8)
    let noAim = try XCTUnwrap(SwingSpace.verified(setup(aim: nil)))
    XCTAssertNil(noAim.world(space.rest))
    mount.invalidate("moved")
    XCTAssertNil(SwingSpace.verified(mount))
    XCTAssertNil(SwingSpace.verified(setup().snapshot(up: V3(0, 1, 0), fps: 120, width: 1920, height: 1080)))
  }

  func testStrayTrailMotionIsExcludedFromBackupTriggers() {
    XCTAssertFalse(SwingInputs.trailWindow(.motion, event: 0.6, end: 1))
    XCTAssertFalse(SwingInputs.trailWindow(.assisted, event: 0.9, end: 1))
    XCTAssertTrue(SwingInputs.trailWindow(.motion, event: 0.78, end: 1))
    XCTAssertTrue(SwingInputs.trailWindow(.departure, event: 0.6, end: 1))
  }

  func testPixelRotationRowReadoutAndSampling() throws {
    let p = SwingInputs.sensor(Pixel(135, 270))
    XCTAssertEqual(p, Pixel(270, 404))
    let point = try XCTUnwrap(SwingInputs.point(p, at: 10.01, event: 10, readout: 0.004, confidence: 0.8))
    XCTAssertEqual(point.time, 0.01 + 0.004 * (404.5 / 540 - 0.5), accuracy: 1e-8)
    XCTAssertNil(SwingInputs.point(Pixel(-1, 20), at: 0, event: 0, readout: 0, confidence: 1))
    XCTAssertTrue(SwingFrames.due(0.01, last: 0))
    XCTAssertFalse(SwingFrames.due(0.10, last: 0.09))
    XCTAssertFalse(SwingFrames.due(0.51, last: 0))
    let n = 960 * 540
    let data = Data(repeating: 22, count: n) + Data(repeating: 75, count: n)
    XCTAssertNil(SwingFrames.buffer(data, index: 2))
    let pixel = try XCTUnwrap(SwingFrames.buffer(data, index: 1))
    XCTAssertEqual(CVPixelBufferLockBaseAddress(pixel, .readOnly), kCVReturnSuccess)
    defer { CVPixelBufferUnlockBaseAddress(pixel, .readOnly) }
    XCTAssertEqual(CVPixelBufferGetBaseAddressOfPlane(pixel, 0)?.load(as: UInt8.self), 75)
    XCTAssertEqual(CVPixelBufferGetBaseAddressOfPlane(pixel, 1)?.load(as: UInt8.self), 128)
  }

  func testPartialEvidenceKeepsObservationsWithoutInventingMotion() throws {
    let mount = setup(aim: nil)
    let space = try XCTUnwrap(SwingSpace.verified(mount))
    let point = SwingObservation(time: 0, pixel: Pixel(349.5, 465), confidence: 0.9)
    let input = SwingInputs(id: UUID(), club: "", mount: mount, event: 2, readout: 0,
      balls: [point], heads: [point])
    let r = SwingReconstruction.combine(input, frames: SwingFrames(), space: space)
    XCTAssertNil(r.airborne)
    XCTAssertNil(r.shaft)
    XCTAssertNil(r.target)
    XCTAssertNil(r.direction)
    XCTAssertTrue(r.skeleton.isEmpty)
    XCTAssertEqual(r.ballObservations.first?.pixel, point.pixel)
    XCTAssertEqual(r.headObservations.first?.pixel, point.pixel)
    XCTAssertEqual(r.notes.count, 4)
  }

  func testARAndStereoProduceTheSameTracksForTheSameGeometry() throws {
    let stereo = try fixture()
    let ar = try fixture(ar: true)
    XCTAssertEqual(ar.conventions["calibrationSource"], "ar")
    XCTAssertEqual(stereo.conventions["calibrationSource"], "stereo")
    XCTAssertEqual(ar.space, stereo.space)
    XCTAssertEqual(ar.target?.body.count, 7)
    XCTAssertEqual(ar.target?.head.count, 7)
    XCTAssertEqual(ar.target?.ball.count, 12)
    let encoder = JSONEncoder()
    encoder.outputFormatting = [.sortedKeys]
    XCTAssertEqual(try encoder.encode(ar.target), try encoder.encode(stereo.target))
    let mapped = try fixture(ar: true, mapped: true)
    XCTAssertEqual(mapped.space, stereo.space)
    XCTAssertEqual(try encoder.encode(mapped.target), try encoder.encode(stereo.target))
  }

  private func fixture(ar: Bool = false, mapped: Bool = false) throws -> SwingReconstruction {
    let mount = setup(ar: ar, mapped: mapped)
    let space = try XCTUnwrap(SwingSpace.verified(mount))
    let frames = SwingFrames()
    var balls = [SwingObservation](), heads = [SwingObservation]()
    // Generate an independent iron arc whose lowest point coincides with
    // the resting center. The club fit never takes this as a constraint.
    let span = sqrt(0.8398 * 0.8398 - 0.36)
    for i in -3...3 {
      let t = Double(i) / 240
      var joints = [String: GolferTracker.Joint]()
      for (side, s) in [("left", -1.0), ("right", 1.0)] {
        func add(_ name: String, _ x: Double, _ h: Double, _ z: Double) throws {
          let point = V3(x - 0.65, h - 1, z)
          joints[side + name] = .init(pixel: try XCTUnwrap(space.project(point)), depth: z, confidence: 0.92)
        }
        try add("Ankle", s * 0.25, 0.08, 3.35)
        try add("Knee", s * 0.20, 0.50, 3.22)
        try add("Hip", s * 0.15, 0.93, 3.31)
        try add("Shoulder", s * 0.20, 1.35, 3.08)
        try add("Elbow", s * 0.19, 1.0, 2.97)
        try add("Wrist", 4 * t + s * 0.045, 0.6 + radius, 2.3 + span)
      }
      for (key, point) in [("neck", V3(-0.65, 0.42, 3.04)), ("head", V3(-0.65, 0.58, 2.95))] {
        joints[key] = .init(pixel: try XCTUnwrap(space.project(point)), depth: point.z, confidence: 0.9)
      }
      frames.body.observe(joints, time: t, space: space)
      let theta = 0.131 * Double(i)
      let head = V3(-0.65 + 4 * t + 0.6 * sin(theta), -0.4 + radius - 0.6 * cos(theta), 2.3)
      heads.append(.init(time: t, pixel: try XCTUnwrap(space.project(head)), confidence: 0.87))
    }
    for i in 1...12 {
      let t = Double(i) / 240
      let p = space.rest + t * V3(31, 8, 1) - V3(0, 4.903325 * t * t, 0)
      balls.append(.init(time: t, pixel: try XCTUnwrap(space.project(p)), confidence: 0.95))
    }
    let input = SwingInputs(id: UUID(), club: "7 iron", mount: mount, event: 5.1,
      readout: 0, balls: balls, heads: heads)
    return SwingReconstruction.combine(input, frames: frames, space: space)
  }

  @MainActor func testReplayFitsCompactPhone() throws {
    let scene = SwingScene(report: try fixture()).background(ink).foregroundStyle(linen)
      .tint(accent).preferredColorScheme(.dark)
    let controller = UIHostingController(rootView: scene)
    let size = CGSize(width: 375, height: 720)
    let window = UIWindow(frame: CGRect(origin: .zero, size: size))
    window.rootViewController = controller
    window.isHidden = false
    defer { window.isHidden = true }
    let view = try XCTUnwrap(controller.view)
    view.frame = window.bounds
    view.layoutIfNeeded()
    XCTAssertLessThanOrEqual(controller.sizeThatFits(in: size).width, size.width + 1)
    let image = UIGraphicsImageRenderer(bounds: view.bounds).image { _ in
      view.drawHierarchy(in: view.bounds, afterScreenUpdates: true)
    }
    let preview = XCTAttachment(image: image)
    preview.name = "Synthetic swing review"
    preview.lifetime = .keepAlways
    add(preview)
  }

  func testThreeTracksShareOneOriginAndClockAcrossExport() throws {
    let input = try fixture()
    let r = try JSONDecoder().decode(SwingReconstruction.self, from: JSONEncoder().encode(input))
    XCTAssertEqual(r.trialID, input.trialID)
    XCTAssertEqual(r.shotID, input.shotID)
    XCTAssertEqual(r.eventSeconds, 5.1)
    XCTAssertEqual(r.flightDepthUncertain, r.airborne?.lowConfidence)
    let target = try XCTUnwrap(r.target)
    XCTAssertEqual(target.body.count, 7)
    XCTAssertEqual(target.head.count, 7)
    XCTAssertEqual(target.grip.count, 7)
    XCTAssertEqual(target.ball.count, 12)
    XCTAssertEqual(target.head.first?.time, target.body.first?.time)
    let wrist = try XCTUnwrap(target.body.first?.joints["leftWrist"])
    XCTAssertEqual(wrist.z, 0.6 + radius, accuracy: 1e-6)
    let head = try XCTUnwrap(target.head.first(where: { $0.time == 0 }))
    XCTAssertLessThan(simd_distance(head.meters, V3(0, 0, radius)), 0.001)
    let ball = try XCTUnwrap(target.ball.last)
    XCTAssertEqual(ball.time, 0.05, accuracy: 1e-8)
    XCTAssertEqual(ball.meters.x, 1.55, accuracy: 0.01)
    XCTAssertEqual(ball.meters.y, -0.05, accuracy: 0.01)
    XCTAssertEqual(try XCTUnwrap(r.direction), -1.85, accuracy: 0.05)
    XCTAssertEqual(r.ballObservations.last?.pixel, r.airborne?.points.last?.pixel)
  }
}
