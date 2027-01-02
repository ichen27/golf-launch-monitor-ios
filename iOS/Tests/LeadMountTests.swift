import XCTest
import simd

@testable import SwingScope

final class LeadMountTests: XCTestCase {
  private let center = Pixel(353, 329)
  private let optics = LeadOptics(isUltraWide: false, width: 1920, height: 1080, fps: 240,
    fx: 677, fy: 677, cx: 479.5, cy: 269.5, focalSource: .format,
    formatFOV: 70.65, distortionCorrection: false)

  @MainActor func testGuidanceMatchesTheActivePolicyAtBothBoundaries() {
    func level(_ tilt: Double, _ roll: Double) -> MountLevel? {
      MountLevel(pose: SIMD2(tilt, roll), close: false, flexibleLead: true)
    }
    let low = LeadMount.fieldTilt.lowerBound, high = LeadMount.fieldTilt.upperBound
    let bank = LeadMount.fieldRoll
    XCTAssertEqual(level(low, -bank)?.correction, .steady)
    XCTAssertEqual(level(high, bank)?.correction, .steady)
    XCTAssertEqual(level(47, -6)?.correction, .steady)
    XCTAssertEqual(level(55, 6)?.correction, .left)
    XCTAssertEqual(level(55, 1.5)?.correction, .steady)
    XCTAssertEqual(level(75, 1.5)?.correction, .steady)
    XCTAssertEqual(level(low - 0.01, 0)?.correction, .down)
    XCTAssertTrue(level(low - 0.01, 0)?.tiltText.hasPrefix("<") == true)
    XCTAssertEqual(level(high + 0.01, bank)?.correction, .left)
    XCTAssertTrue(level(high + 0.01, bank)?.tiltText.hasPrefix(">") == true)
    XCTAssertEqual(level(low, -bank - 0.01)?.correction, .right)
    XCTAssertTrue(level(low, -bank - 0.01)?.rollText.hasPrefix("<") == true)
    XCTAssertNotNil(StrikeProcessor.alignment(tilt: low, roll: bank))
    XCTAssertNotNil(StrikeProcessor.alignment(tilt: low, roll: bank, close: true, flexibleLead: true))
    XCTAssertNotNil(StrikeProcessor.alignment(tilt: low, roll: bank, ultraWide: true, flexibleLead: true))
    XCTAssertNotNil(StrikeProcessor.alignment(tilt: .nan, roll: 0, flexibleLead: true))
  }

  func testMovingThroughTheExpandedRangeInvalidatesTheOldAim() {
    XCTAssertFalse(LeadMount.staleAim(from: SIMD2(42, 3), tilt: 43, roll: 2))
    XCTAssertTrue(LeadMount.staleAim(from: SIMD2(42, 3), tilt: 42, roll: -1))
    XCTAssertTrue(LeadMount.staleAim(from: SIMD2(42, 3), tilt: 47, roll: 0))
    XCTAssertTrue(LeadMount.staleAim(from: SIMD2(47, 0), tilt: 42, roll: 3))
    XCTAssertFalse(LeadMount.staleAim(from: SIMD2(47, 0), tilt: 51, roll: 0))
  }

  func testNativeFlightRoomAndFramingAreIndependentOfCoarseSize() {
    let boundary = Pixel(329.5, 324)
    XCTAssertNil(LeadMount.framingIssue(point: boundary, diameter: 20))
    XCTAssertEqual(LeadMount.framingIssue(point: Pixel(329.51, 324), diameter: 20), .room)
    XCTAssertNil(LeadMount.framingIssue(point: center, diameter: 19))
    XCTAssertEqual(LeadMount.framingIssue(point: center, diameter: 20), .room)
    XCTAssertNil(LeadMount.framingIssue(point: center, diameter: 20, preview: true))
    XCTAssertEqual(LeadMount.framingIssue(point: center, diameter: 22.01), .large)
    XCTAssertNil(LeadMount.framingIssue(point: Pixel(421, 324), diameter: 17))
    XCTAssertEqual(LeadMount.framingIssue(point: Pixel(422, 324), diameter: 17), .outside)
    XCTAssertEqual(LeadMount.framingIssue(point: Pixel(181, 324), diameter: 17, preview: true), .outside)
    XCTAssertEqual(LeadMount.framingIssue(point: Pixel(330, 204), diameter: 17), .outside)
    XCTAssertEqual(LeadMount.framingIssue(point: Pixel(330, 410), diameter: 17), .outside)
    XCTAssertNil(LeadMount.framingIssue(point: LeadMount.fieldAddress, diameter: 20))
    let scale = LeadRestScale(manualMeters: 1.1, heightMeters: 1.1, diameters: [19, 19, 19.3])
    XCTAssertEqual(scale.fieldIssue(at: center), .room)
  }

  func testExtendedManualMeasurementKeepsAnIndependentScaleCheck() throws {
    var c = Calibration.initial
    c.height = 1.14
    c.focal = 677
    c.ball = LeadMount.fieldAddress
    c.tee = 0
    let a = 42.0 * Double.pi / 180
    c.up = V3(0, cos(a), -sin(a))
    c.matStart = Pixel(180, 320)
    c.target = Pixel(720, 320)
    let setup = LiveBall3D.Setup(position: .lead, measured: nil, manual: true, camera: c, hasAim: true)
    let space = try setup.resolve()
    func reading(_ height: Double) throws -> LeadRestScale {
      let d = try XCTUnwrap(LeadMount.diameter(point: c.ball, up: c.up, height: height,
        focal: 2 * c.focal, areaEquivalent: true))
      return try XCTUnwrap(LeadRestScale.estimate(in: space, address: c.ball, sizes: [d, d, d]))
    }
    let consistent = try reading(1.17)
    XCTAssertTrue(consistent.matches(space, address: c.ball, extendedLead: true))
    XCTAssertFalse(consistent.matches(space, address: c.ball))
    let undersized = try reading(1.23)
    XCTAssertEqual(undersized.fieldIssue(at: c.ball), .height)
    XCTAssertFalse(undersized.matches(space, address: c.ball, extendedLead: true))
  }

  private func trial(extended: Bool = true, height: Double = 1.18,
    position: StereoCalibration.Position = .lead) -> StereoTrial? {
    var cadence = StereoCadence()
    for n in 0...144 { cadence.append(10 + Double(n) / 240) }
    let pitch = 42.0 * Double.pi / 180, roll = 3.0 * Double.pi / 180
    return StereoTrial.ballCalibration(heights: Array(repeating: height, count: 6),
      centers: Array(repeating: center, count: 6), times: (1...6).map { 10 + Double($0) / 10 },
      up: V3(sin(roll) * cos(pitch), cos(roll) * cos(pitch), -sin(pitch)), focal: 1354,
      cadence: cadence, position: position, focalSource: .frame, extendedLead: extended)
  }

  func testAnotherBallOrTeeCanConsumeRemainingFlightRoom() {
    let pitch = 42.0 * Double.pi / 180
    var camera = Calibration.initial
    camera.up = V3(0, cos(pitch), -sin(pitch))
    camera.height = 1.18
    camera.focal = 760
    camera.tee = 0
    let first = Pixel(300, 327)
    XCTAssertNil(LeadMount.projectedIssue(at: first, camera: camera))
    XCTAssertEqual(LeadMount.projectedIssue(at: Pixel(343, 327), camera: camera), .room)
    camera.tee = 0.04
    XCTAssertEqual(LeadMount.projectedIssue(at: first, camera: camera), .room)
  }

  func testCameraLineIsLevelAndRightwardAcrossTheBox() throws {
    for roll in [-6.0, 0, 6] {
      let angle = roll * Double.pi / 180
      let up = V3(0.8 * sin(angle), 0.8 * cos(angle), -0.6)
      for p in [Pixel(182, 205), center, Pixel(421, 409)] {
        let (a, b) = try XCTUnwrap(LeadMount.cameraLine(through: p, up: up))
        XCTAssertGreaterThan(b.x, a.x)
        XCTAssertEqual(simd_dot(V3(b.x - a.x, a.y - b.y, 0), up), 0, accuracy: 1e-9)
        XCTAssertEqual(a.y + (p.x - a.x) * (b.y - a.y) / (b.x - a.x), p.y, accuracy: 1e-9)
      }
    }
    XCTAssertNil(LeadMount.cameraLine(through: center, up: .zero))
    XCTAssertNil(LeadMount.cameraLine(through: Pixel(422, 329), up: V3(0, 0.8, -0.6)))
  }

  @MainActor func testBoxSetsCameraReferenceButStillNeedsALiveLock() throws {
    let monitor = StrikeMonitor(regulation: true, boxSetup: true)
    monitor.openedCamera(rate: 240, ultraWide: false)
    monitor.observePose(tilt: 42, roll: 3)
    monitor.installStereo(try XCTUnwrap(trial()))
    XCTAssertTrue(monitor.showingBox)
    XCTAssertTrue(monitor.cameraRelative)
    XCTAssertEqual(monitor.acquisitionZone.center, LeadMount.fieldAddress)
    XCTAssertEqual(monitor.acquisitionZone.radius, LeadMount.fieldRadius)
    XCTAssertFalse(monitor.marking)
    XCTAssertNotNil(monitor.target)
    XCTAssertFalse(monitor.boxCanStart)
    XCTAssertFalse(monitor.ready)
    monitor.showDetailedSetup(align: true)
    XCTAssertTrue(monitor.drawingAim)
    XCTAssertEqual(monitor.acquisitionZone.radius, StrikeMonitor.zoneRadius)
    XCTAssertFalse(monitor.cameraRelative)
    XCTAssertNil(monitor.target)
    XCTAssertFalse(monitor.boxCanStart)
  }

  func testFieldCalibrationVerifiesStoredFramingAndVersion() throws {
    XCTAssertNil(trial(extended: false))
    XCTAssertNil(trial(position: .trail))
    XCTAssertNil(trial(height: 0.65))
    XCTAssertNil(trial(height: 1.04))
    XCTAssertNil(trial(height: 1.85))
    let source = try XCTUnwrap(trial())
    let data = try JSONEncoder().encode(source)
    var restored = try JSONDecoder().decode(StereoTrial.self, from: data)
    XCTAssertEqual(restored.version, 15)
    XCTAssertEqual(StereoCalibration(trial: restored, position: .lead, manualHeightMeters: nil).heightMeters, 1.18)
    restored.version = 13
    XCTAssertFalse(restored.handoffPassed)
    restored = source
    let saved = try XCTUnwrap(restored.ballSetup)
    restored.ballSetup = .init(heights: saved.heights, centers: Array(repeating: Pixel(550, 329), count: 6),
      times: saved.times, up: saved.up, focalSource: saved.focalSource)
    XCTAssertFalse(restored.handoffPassed)
  }

  @MainActor func testFieldTrialRequiresRightwardAimAndStillResetsOnMotion() throws {
    let monitor = StrikeMonitor(regulation: true)
    monitor.openedCamera(rate: 240, ultraWide: false)
    monitor.installStereo(try XCTUnwrap(trial()))
    monitor.observePose(tilt: 42, roll: 3)
    XCTAssertFalse(monitor.ready)
    guard LeadPlayTracker.linked && LeadPlayTracker.ready else {
      XCTAssertNotNil(monitor.mountIssue)
      XCTAssertFalse(monitor.canStart)
      return
    }
    XCTAssertNil(monitor.mountIssue)
    XCTAssertTrue(monitor.leadMountGuide.contains("38°–47° down · ±6° roll"))
    XCTAssertTrue(monitor.leadMountGuide.contains("45°–75° down · ±1.5° roll"))
    XCTAssertFalse(monitor.canCheckStereo)
    let a = CGPoint(x: 160, y: 340), b = CGPoint(x: 790, y: 330)
    monitor.drawAim(from: b, to: a)
    XCTAssertNotNil(monitor.markError)
    XCTAssertNil(monitor.target)
    monitor.undoAim()
    monitor.drawAim(from: a, to: b)
    XCTAssertEqual(monitor.target, b)
    monitor.opticalEnabled = true
    XCTAssertNotNil(monitor.mountIssue)
    monitor.opticalEnabled = false
    monitor.observePose(tilt: 46, roll: 3)
    XCTAssertNil(monitor.target)
    XCTAssertFalse(monitor.canStart)
  }

  func testOnlySupportedNativeAddressCanTriggerOutsideOriginalAngles() throws {
    func run(radius: Double = 10.5, x: Int = 353, tilt: Double = 42, roll: Double = 3,
      right: Bool = true, enabled: Bool = true, boxed: Bool = false
    ) -> (locked: Bool, message: String?, burst: StrikeCapture?) {
      let line = StrikeProcessor.Placement(lensCM: 104, teeMM: 0,
        first: Pixel(170, 320), second: Pixel(780, 320), cameraRelative: boxed)
      let processor = StrikeProcessor()
      let aim = StrikeProcessor.Aim(x: Double(x), y: 329, direction: right ? 1 : -1,
        placement: line, nativeFlight: true, flexibleLead: enabled)
      let empty = [UInt8](repeating: 55, count: 960 * 540)
      var disk = empty
      for y in 310...348 {
        for i in (x - 18)...(x + 18) where hypot(Double(i - x), Double(y - 329)) < radius {
          disk[y * 960 + i] = 225
        }
      }
      var locked = false, message: String?
      for n in 0...48 {
        let update = (n <= 23 ? disk : empty).withUnsafeBufferPointer { pixels in
          processor.observe(luma: pixels.baseAddress!, width: 960, height: 540, stride: 960,
            time: Double(n) / 240, fov: optics.fieldOfView, tilt: tilt, roll: roll, aim: aim,
            revision: 1, leadOptics: optics)
        }
        if update?.ball != nil { locked = true }
        if let issue = update?.placementError { message = issue }
        if let burst = update?.burst { return (locked, message, burst) }
      }
      return (locked, message, nil)
    }
    XCTAssertFalse(run(enabled: false).locked)
    XCTAssertFalse(run(right: false).locked)
    XCTAssertFalse(run(tilt: 60).locked)
    let small = run(radius: 5.75)
    XCTAssertFalse(small.locked)
    XCTAssertNil(small.burst)
    XCTAssertEqual(small.message, LeadBallIssue.small.hint)
    XCTAssertEqual(run(radius: 14).message, LeadBallIssue.large.hint)
    XCTAssertEqual(run(x: 535).message, LeadBallIssue.outside.hint)
    XCTAssertTrue(run(radius: 7, tilt: 47, roll: 0).locked)
    XCTAssertTrue(run(radius: 7, tilt: 47, roll: 0, boxed: true).locked)
    XCTAssertTrue(run(radius: 7, x: 380, tilt: 47, roll: 0).locked)
    XCTAssertTrue(run(radius: 7, x: 380, tilt: 47, roll: 0, boxed: true).locked)
    let outside = run(radius: 7, x: 432, tilt: 47, roll: 0, boxed: true)
    XCTAssertFalse(outside.locked)
    XCTAssertNil(outside.burst)
    XCTAssertEqual(outside.message, LeadBallIssue.outside.hint)
    let borderline = run(radius: 8)
    XCTAssertTrue(borderline.locked)
    XCTAssertNotNil(borderline.burst)
    XCTAssertNil(LeadMount.framingIssue(point: center, diameter: 16.65, preview: true))
    XCTAssertEqual(LeadMount.framingIssue(point: center, diameter: 16.65), .small)
    let ok = run()
    XCTAssertTrue(ok.locked)
    XCTAssertTrue(try XCTUnwrap(ok.burst).extendedLead)
  }

  func testBadNativeScaleRetainsAnAttemptWithoutSpinOrFlight() throws {
    let preview = Data(repeating: 55, count: 960 * 540)
    var native = Data(repeating: 55, count: 1920 * 1080)
    for y in 630...687 {
      for x in 676...737 where hypot(Double(x) - 706.5, Double(y) - 658.5) < 15 {
        native[1920 * y + x] = 225
      }
    }
    let frames = (0..<24).map { i in
      StrikeCapture.Frame(time: Double(i) / 240, pixels: preview, optics: optics, nativeLuma: native)
    }
    let rest = StrikeSample(x: center.x, y: center.y, diameter: 16.65, time: frames[10].time)
    let placement = StrikeProcessor.Placement(lensCM: 144, teeMM: 0,
      first: Pixel(170, 320), second: Pixel(780, 320), cameraRelative: true)
    let capture = StrikeCapture(frames: frames, samples: [rest], width: 960, height: 540,
      fov: optics.fieldOfView, tilt: 42, roll: 3, direction: 1, placement: placement,
      leadOptics: optics, extendedLead: true)
    let attempt = StrikeAttempt.fromCamera(capture, manual: true, opticalEnabled: false)
    XCTAssertEqual(attempt.burst.id, capture.id)
    let live = try XCTUnwrap(attempt.burst.live3D)
    XCTAssertTrue(live.extendedLead == true)
    XCTAssertNotNil(live.issue)
    if LeadPlayTracker.linked {
      XCTAssertEqual(live.issue, LeadBallIssue.small.hint)
      XCTAssertNotNil(live.addressCheck)
    }
    XCTAssertNil(attempt.launch)
    XCTAssertNil(attempt.spin.rpm)
    XCTAssertNil(attempt.flight)

    // Exercise the saved no-read path with the original trigger and solved
    // metadata. No native planes are necessary to review a rejected shot.
    let root = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    defer { try? FileManager.default.removeItem(at: root) }
    var rejected = attempt.burst
    rejected.releaseSavedSensorPlanes()
    try rejected.save(in: root)
    let dir = root.appendingPathComponent(rejected.id.uuidString)
    let saved = try SavedImpact.load(dir, name: "Strike")
    XCTAssertEqual(saved.reading, "No read")
    XCTAssertTrue(saved.metadata.cameraRelative == true)
    XCTAssertTrue(ImpactTrace(saved).cameraRelative)
    let url = dir.appendingPathComponent("capture.json")
    let raw = try JSONSerialization.jsonObject(with: Data(contentsOf: url))
    var metadata = try XCTUnwrap(raw as? [String: Any])
    for (key, value) in [("downTiltDegrees", 55), ("direction", -1)] {
      let modified = metadata.merging([key: value]) { _, updated in updated }
      try JSONSerialization.data(withJSONObject: modified).write(to: url)
      XCTAssertThrowsError(try SavedImpact.load(dir, name: "Strike"))
    }
    metadata["estimates"] = ["ballMPH": 99.0]
    try JSONSerialization.data(withJSONObject: metadata).write(to: url)
    XCTAssertThrowsError(try SavedImpact.load(dir, name: "Strike"))
  }
}
