import CoreMedia
import Foundation
import SwiftUI
import XCTest

@testable import SwingScope

final class StrikeCaptureTests: XCTestCase {
  func testARProbeKeepsFiveSpacedFramesAndRestartsAfterFocusOrTimingLoss() throws {
    for scenario in ["steady", "focus", "startup"] {
      var timing = StereoHandoffTiming()
      var window = StereoProbe.ARWindow()
      var result: StereoProbe.Sample?
      for i in 0...320 {
        // A dropped interval after collection begins must discard the
        // incomplete sequence together with the original timing window.
        if scenario == "startup" && (115...117).contains(i) { continue }
        let seconds = Double(i) / 239.49
        let ready = timing.ready(at: seconds, rate: 240)
        let focus = scenario == "focus" && (118...130).contains(i)
        guard window.needsImage(cadence: timing.cadence, ready: ready, adjustingFocus: focus)
        else { continue }
        let frame = StereoFrame(width: 1920, height: 1080, luma: [], fx: 1354, fy: 1354,
          cx: 960, cy: 540, pts: seconds)
        let sample = StereoProbe.Sample(frame: frame, measured: false, cadence: timing.cadence,
          up: V3(sin(seconds), -cos(seconds), 0), rate: 240, startupCadence: timing.startup,
          motionTime: seconds - 0.008)
        if let complete = window.add(sample) {
          result = try complete.get()
          break
        }
      }
      let sample = try XCTUnwrap(result)
      let times = sample.earlierFrames.map(\.pts) + [sample.frame.pts]
      XCTAssertEqual(times.count, 5)
      XCTAssertEqual(sample.earlierUps.count, 4)
      XCTAssertEqual(sample.earlierMotionTimes + [sample.motionTime], times.map { Optional($0 - 0.008) })
      XCTAssertEqual(sample.cadence.last, sample.frame.pts)
      XCTAssertTrue(sample.cadence.sustained240)
      let first = try XCTUnwrap(times.first)
      XCTAssertTrue((0.10...0.20).contains(sample.frame.pts - first))
      for (a, b) in zip(times, times.dropFirst()) { XCTAssertGreaterThanOrEqual(b - a, 0.032) }
      for (frame, up) in zip(sample.earlierFrames, sample.earlierUps) {
        // The optimized field build can round the sine by a few ulps.
        XCTAssertEqual(up.x, sin(frame.pts), accuracy: 4 * Double.ulpOfOne)
      }
      if scenario == "focus" { XCTAssertGreaterThan(first, 130 / 239.49) }
      if scenario == "startup" {
        let last = try XCTUnwrap(sample.startupCadence?.last)
        XCTAssertGreaterThan(first, last)
      }
    }
  }

  func testARProbeRejectsChangingCalibrationSourceAndResolution() {
    var window = StereoProbe.ARWindow()
    func sample(width: Int = 1920, measured: Bool) -> StereoProbe.Sample {
      let frame = StereoFrame(width: width, height: 1080, luma: [], fx: 1354, fy: 1354,
        cx: 960, cy: 540, pts: 1)
      return StereoProbe.Sample(frame: frame, measured: measured, cadence: StereoCadence(),
        up: V3(0, -1, 0), rate: 240)
    }
    XCTAssertNil(window.add(sample(measured: false)))
    XCTAssertThrowsError(try window.add(sample(measured: true))?.get())
    XCTAssertThrowsError(try window.add(sample(width: 1280, measured: false))?.get())
  }

  func testImpactPositionsCompareMainWithBehindExposureThenRestoreShotLimits() {
    for preference in [ExposureLimit.auto, .twoMS, .oneMS] {
      let behind = preference.setupLimit.duration(minimum: CMTime(value: 1, timescale: 12000),
        maximum: CMTime(value: 1, timescale: 30), frame: CMTime(value: 1, timescale: 240))
      XCTAssertEqual(behind.seconds, preference == .oneMS ? 0.001 : 0.002, accuracy: 1e-9)
      for foam in [false, true] {
        XCTAssertEqual(StrikeCamera.exposureLimit(foam: foam, setup: preference).seconds,
          behind.seconds, accuracy: 1e-9)
        XCTAssertEqual(StrikeCamera.exposureLimit(foam: foam, setup: nil).seconds,
          foam ? 0.001 : 1.0 / 6000, accuracy: 1e-9)
      }
    }
  }

  func testOnlyFoamAllowsLongerExposureForIndoorPractice() {
    XCTAssertEqual(StrikeCamera.exposureLimit(foam: true).seconds, 1.0 / 1000, accuracy: 1e-9)
    XCTAssertEqual(StrikeCamera.exposureLimit(foam: false).seconds, 1.0 / 6000, accuracy: 1e-9)
  }

  @MainActor func testLeadTeeRestoresPerClubAndRejectsInvalidHeights() throws {
    let name = UUID().uuidString
    let defaults = try XCTUnwrap(UserDefaults(suiteName: name))
    defer { defaults.removePersistentDomain(forName: name) }
    let monitor = StrikeMonitor(leadClub: "Driver", defaults: defaults)
    XCTAssertEqual(monitor.teeMM, 35)
    XCTAssertTrue(monitor.setTeeHeight(0))
    XCTAssertTrue(monitor.selectClub("2 hybrid"))
    XCTAssertTrue(monitor.setTeeHeight(102))
    for invalid in [-1, 103] { XCTAssertFalse(monitor.setTeeHeight(invalid)) }
    XCTAssertEqual(monitor.teeMM, 102)
    XCTAssertTrue(monitor.selectClub("Driver"))
    XCTAssertEqual(monitor.teeMM, 0)
    let reopened = StrikeMonitor(leadClub: "2 hybrid", defaults: defaults)
    XCTAssertEqual(reopened.teeMM, 102)
    XCTAssertTrue(reopened.selectClub("7 wood"))
    XCTAssertEqual(reopened.teeMM, 0)
    XCTAssertTrue(reopened.setTeeHeight(1))
    XCTAssertEqual(reopened.teeMM, 1)
    XCTAssertNil(ClubBag.TeeSetup.trail.saved("7 wood", defaults: defaults))
  }

  @MainActor func testCloseClubSelectionStaysWithinCalibratedModels() {
    let monitor = StrikeMonitor(close: true, closeDriver: true)
    XCTAssertEqual(monitor.club, "Driver")
    for unsupported in ["", "3 wood", "5 iron", "7 hybrid", "PW"] {
      XCTAssertFalse(monitor.selectClub(unsupported))
    }
    XCTAssertEqual(monitor.club, "Driver")
    XCTAssertEqual(monitor.teeMM, 35)
    XCTAssertTrue(monitor.selectClub("7 iron"))
    XCTAssertEqual(monitor.teeMM, 0)
    XCTAssertTrue(monitor.setTeeHeight(4))
    XCTAssertTrue(monitor.selectClub("7 iron"))
    XCTAssertEqual(monitor.teeMM, 4)
    monitor.toggleAim()
    XCTAssertFalse(monitor.selectClub("Driver"))
    monitor.toggleAim()
    XCTAssertTrue(monitor.selectClub("Driver"))
    XCTAssertEqual(monitor.teeMM, 35)
  }

  @MainActor func testLeadClearAndReselectKeepTheGolfersClubAndMeasuredTee() throws {
    let suite = UUID().uuidString
    let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
    defer { defaults.removePersistentDomain(forName: suite) }
    let owner = UUID()
    defaults.set("Driver", forKey: ClubBag.key)
    let monitor = StrikeMonitor(leadClub: "SW 56°", golferID: owner, defaults: defaults)
    XCTAssertTrue(monitor.setTeeHeight(12))
    XCTAssertTrue(monitor.selectClub("SW 56°"))
    XCTAssertEqual(ClubBag.current(for: owner, defaults: defaults), "SW 56°")
    monitor.toggleAim()
    XCTAssertNotNil(monitor.clubSelectionIssue(""))
    XCTAssertFalse(monitor.selectClub(""))
    XCTAssertFalse(monitor.setTeeHeight(30))
    XCTAssertEqual(monitor.teeMM, 12)
    monitor.toggleAim()
    XCTAssertTrue(monitor.selectClub(""))
    XCTAssertEqual(monitor.teeMM, 0)
    XCTAssertTrue(monitor.setTeeHeight(23))
    XCTAssertTrue(monitor.selectClub(""))
    XCTAssertEqual(monitor.teeMM, 0)
    let reopened = StrikeMonitor(golferID: owner, defaults: defaults)
    XCTAssertEqual(reopened.club, "")
    XCTAssertTrue(reopened.selectClub("SW 56°"))
    XCTAssertEqual(reopened.teeMM, 12)
    XCTAssertEqual(ClubBag.current(defaults: defaults), "Driver")
  }

  func testTrailBurstUsesSelectedClubAndDetectsDepartureBeforePreview() throws {
    let mat = [UInt8](repeating: 55, count: 960 * 540)
    var ball = mat
    for y in 323...347 {
      for x in 388...412 where hypot(Double(x - 400), Double(y - 335)) < 11.5 {
        ball[960 * y + x] = 222
      }
    }
    for driver in [true, false] {
      let processor = StrikeProcessor(close: true, closeDriver: !driver)
      let club = driver ? "Driver" : "7 iron"
      let aim = StrikeProcessor.Aim(x: 400, y: 335, direction: 1, club: club)
      var captured: StrikeCapture?
      for frame in 0...45 {
        let update = (frame <= 22 ? ball : mat).withUnsafeBufferPointer { pixels in
          processor.observe(
            luma: pixels.baseAddress!, width: 960, height: 540, stride: 960,
            time: Double(frame) / 240, fov: 65, tilt: 52.38, roll: 0, aim: aim, revision: 1)
        }
        if frame == 22 { XCTAssertFalse(processor.collectingFlight) }
        if frame == 23 {
          XCTAssertNil(update)
          XCTAssertTrue(processor.collectingFlight)
        }
        if let burst = update?.burst { captured = burst }
      }
      let burst = try XCTUnwrap(captured)
      XCTAssertFalse(processor.collectingFlight)
      XCTAssertEqual(burst.club, club)
      XCTAssertEqual(burst.closeDriver, driver)
    }
  }

  func testAlignmentAndDropRecovery() {
    XCTAssertNil(StrikeProcessor.alignment(tilt: 58, roll: 1))
    for (tilt, roll) in [(30.0, 0.0), (58, 4), (.nan, 0), (60, 180), (90, 0)] {
      XCTAssertNotNil(StrikeProcessor.alignment(tilt: tilt, roll: roll))
    }
    let processor = StrikeProcessor()
    let aim = StrikeProcessor.Aim(x: 320, y: 270, direction: 1)
    var mat = [UInt8](repeating: 55, count: 960 * 540)
    for y in 260...280 {
      for x in 310...330 where hypot(Double(x - 320), Double(y - 270)) < 9 {
        mat[960 * y + x] = 222
      }
    }
    var last: StrikeProcessor.Update?
    func frame(_ i: Int, _ revision: Int, tilt: Double = 58) {
      let change = mat.withUnsafeBufferPointer { image in
        processor.observe(
          luma: image.baseAddress!, width: 960, height: 540, stride: 960,
          time: Double(i) / 240, fov: 65, tilt: tilt, roll: 0, aim: aim, revision: revision)
      }
      if let change { last = change }
    }
    for i in 0...25 { frame(i, 0) }
    XCTAssertNotNil(last?.ball)
    frame(26, 1)
    XCTAssertNil(last?.ball)
    for i in 27...50 { frame(i, 1) }
    XCTAssertNotNil(last?.ball)
    frame(59, 1)
    XCTAssertNil(last?.ball)
    for i in 60...90 { frame(i, 1, tilt: 25) }
    XCTAssertNotNil(last?.detected)
    XCTAssertNil(last?.ball)
    XCTAssertNil(last?.burst)
  }

  func testFoamAcrossZoneUsesChromaAndPreservesLumaWithoutRegulationMetrics() throws {
    let foam = PracticeBall(material: .eva, grams: 7, diameterMM: 42.6)
    for width in [640, 960] {
      let height = width * 9 / 16
      let pitch = width * 2 + 16
      let luma = [UInt8](repeating: 50, count: 960 * 540)
      let neutral = [UInt8](repeating: 128, count: pitch * height)
      // Orange disk and mat have equal luminance. Its center is 65 pixels
      // off the zone center and should be invisible to white-ball tracking.
      var orange = neutral
      let scale = Double(width) / 960
      for y in Int(255 * scale)...Int(285 * scale) {
        for x in Int(370 * scale)...Int(400 * scale)
          where hypot(Double(x) / scale - 385, Double(y) / scale - 270) <= 10 {
          orange[y * pitch + x * 2 + 1] = 214
        }
      }
      let processor = StrikeProcessor()
      var aim = StrikeProcessor.Aim(x: 320, y: 270, direction: 1, zoneRadius: 84)
      var update: StrikeProcessor.Update?
      var captured: StrikeCapture?
      func feed(_ range: ClosedRange<Int>, _ color: [UInt8], revision: Int) {
        luma.withUnsafeBufferPointer { surface in
          color.withUnsafeBufferPointer { pixels in
            for i in range {
              let frame = processor.observe(
                luma: surface.baseAddress!, width: 960, height: 540, stride: 960,
                time: Double(i) / 240, fov: 65, tilt: 58, roll: 0, aim: aim, revision: revision,
                chroma: .init(bytes: pixels.baseAddress!, width: width, height: height, pitch: pitch))
              if let frame { update = frame }
              if let burst = frame?.burst { captured = burst }
            }
          }
        }
      }
      feed(0...21, orange, revision: 0)
      XCTAssertNil(update?.detected)
      aim.foam = foam
      aim.zoneRadius = 32
      feed(22...44, orange, revision: 1)
      XCTAssertNil(update?.detected)
      aim.zoneRadius = 84
      aim.editing = true
      feed(45...67, orange, revision: 2)
      XCTAssertNotNil(update?.detected)
      XCTAssertNil(update?.ball)
      feed(68...90, neutral, revision: 2)
      XCTAssertNil(captured)
      aim.editing = false
      feed(91...114, orange, revision: 3)
      XCTAssertEqual(try XCTUnwrap(update?.ball).x, 385, accuracy: 1)
      feed(115...136, neutral, revision: 3)
      let burst = try XCTUnwrap(captured)
      XCTAssertEqual(burst.foam, foam)
      XCTAssertEqual(burst.frames.first?.pixels[270 * 960 + 385], 50)
      let attempt = StrikeAttempt(burst, opticalEnabled: true)
      XCTAssertNil(attempt.launch)
      XCTAssertNil(attempt.club)
      XCTAssertNil(attempt.spin.rpm)
      XCTAssertNil(attempt.flight)
      XCTAssertEqual(attempt.ballRefinements, 0)
    }
  }

  @MainActor func testAimSetsTrackingDirectionAndMovingBoxPreservesTheLine() {
    let monitor = StrikeMonitor()
    monitor.observePose(tilt: 58, roll: 0)
    monitor.toggleAim()
    monitor.mark(CGPoint(x: 600, y: 320))
    monitor.mark(CGPoint(x: 602, y: 420))
    XCTAssertTrue(monitor.marking)
    XCTAssertNotNil(monitor.markError)
    monitor.mark(CGPoint(x: 250, y: 305))
    XCTAssertFalse(monitor.marking)
    XCTAssertEqual(monitor.direction, -1)
    XCTAssertEqual(monitor.zoneCenter, CGPoint(x: 604, y: 329))
    monitor.mark(CGPoint(x: 0, y: 540))
    XCTAssertEqual(monitor.zoneCenter, CGPoint(x: 84, y: 455))
    XCTAssertEqual(monitor.firstMark, CGPoint(x: 600, y: 320))
    XCTAssertEqual(monitor.target, CGPoint(x: 250, y: 305))
    monitor.toggleAim()
    XCTAssertNil(monitor.target)
    XCTAssertFalse(monitor.marking)
    monitor.toggleAim()
    monitor.mark(CGPoint(x: 250, y: 305))
    monitor.mark(CGPoint(x: 600, y: 320))
    XCTAssertEqual(monitor.direction, 1)
    XCTAssertEqual(monitor.zoneCenter, CGPoint(x: 84, y: 455))
    let close = StrikeMonitor(close: true)
    close.observePose(tilt: StrikeCapture.closeTilt, roll: 0)
    close.toggleAim()
    close.mark(CGPoint(x: 500, y: 320))
    close.mark(CGPoint(x: 170, y: 305))
    XCTAssertTrue(close.marking)
    XCTAssertEqual(close.direction, 1)
    XCTAssertNotNil(close.markError)
  }

  func testExportRetainsNoReadFramesAndSensorTime() throws {
    let folder = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    defer { try? FileManager.default.removeItem(at: folder) }
    let frames = [
      StrikeCapture.Frame(time: 5.0, pixels: Data([11, 12]), exposure: 0.00015),
      StrikeCapture.Frame(time: 5.004, pixels: Data([13, 14]), exposure: 0.00016),
    ]
    let burst = StrikeCapture(
      frames: frames, samples: [], width: 2, height: 1, fov: 66,
      tilt: 58, roll: 0, direction: -1)
    let attempt = StrikeAttempt(burst)
    XCTAssertNil(attempt.launch)
    XCTAssertNil(attempt.flight)
    XCTAssertNil(attempt.spin.rpm)
    try burst.save(in: folder, readings: attempt.readings)
    let dir = folder.appendingPathComponent(burst.id.uuidString)
    let data = try Data(contentsOf: dir.appendingPathComponent("capture.json"))
    let metadata = try XCTUnwrap(JSONSerialization.jsonObject(with: data) as? [String: Any])
    XCTAssertEqual(metadata["timesSeconds"] as? [Double], [5, 5.004])
    let exposures = try XCTUnwrap(metadata["deviceExposureSeconds"] as? [Double])
    XCTAssertEqual(exposures.count, 2)
    XCTAssertEqual(try XCTUnwrap(exposures.first), 0.00015, accuracy: 1e-12)
    XCTAssertEqual(try XCTUnwrap(exposures.last), 0.00016, accuracy: 1e-12)
    XCTAssertEqual(
      try Data(contentsOf: dir.appendingPathComponent("frames.gray")), Data([11, 12, 13, 14]))
    XCTAssertThrowsError(try burst.save(in: folder))
    XCTAssertEqual(try FileManager.default.contentsOfDirectory(atPath: folder.path).count, 1)
  }

  func testTrailSideExportRecordsCameraAndClubEvenOnMisses() throws {
    let folder = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    defer { try? FileManager.default.removeItem(at: folder) }
    for driver in [false, true] {
      let burst = StrikeCapture(
        frames: [], samples: [], width: 960, height: 540, fov: 67, tilt: 52.38, roll: 0,
        direction: 1, close: true, closeDriver: driver)
      let attempt = StrikeAttempt(burst)
      XCTAssertNil(attempt.club)
      XCTAssertNil(attempt.flight)
      try burst.save(in: folder, readings: attempt.readings)
      let url = folder.appendingPathComponent(burst.id.uuidString).appendingPathComponent("capture.json")
      let file = try JSONSerialization.jsonObject(with: Data(contentsOf: url))
      let metadata = try XCTUnwrap(file as? [String: Any])
      XCTAssertEqual(metadata["cameraModel"] as? String, "horizontalClose")
      XCTAssertEqual(metadata["club"] as? String, driver ? "Driver" : "7 iron")
      XCTAssertEqual(metadata["assumedYawDegrees"] as? Double, 19.12)
      XCTAssertNil(attempt.readings["spinRPM"])
      XCTAssertNil(attempt.readings["estimatedLateralMM"])
    }
  }

  func testMissingOrInvalidEstimateDoesNotInventSpin() {
    let fit = StrikeFit(
      version: 1, branches: [.init(count: 14, rpm: [], axis: [])], scaleWeights: [],
      clubWeights: [:])
    let ball = Launch(
      mph: 125, elevation: 16, direction: 3, impactSeconds: 1, medianPixelError: 0.2)
    XCTAssertNil(fit.predict(ball, nil))
  }
}

extension StrikeCaptureTests {
  @MainActor func testSeparateMeasuredHeightsForSideMounts() throws {
    let name = UUID().uuidString
    let defaults = try XCTUnwrap(UserDefaults(suiteName: name))
    defer { defaults.removePersistentDomain(forName: name) }
    defaults.set(3.5, forKey: PortraitLensHeight.key)
    defaults.set(160, forKey: "Dimple.impact.leadLensCM")
    let monitor = StrikeMonitor(defaults: defaults)
    XCTAssertNil(monitor.lensHeight)
    XCTAssertNil(SideLensHeight.load(.trail, defaults: defaults))
    let trail = try XCTUnwrap(SideLensHeight(" 2,125 ", position: .trail))
    trail.save(.trail, defaults: defaults)
    XCTAssertEqual(trail.centimeters, 65)
    XCTAssertEqual(Session.liveSetup(defaults: defaults).height, 0.65, accuracy: 0.0001)
    XCTAssertNil(SideLensHeight.load(.lead, defaults: defaults))
    let lead = try XCTUnwrap(SideLensHeight("6.5", position: .lead))
    monitor.setLensHeight(lead)
    XCTAssertEqual(monitor.lensCM, 198)
    XCTAssertEqual(StrikeMonitor(defaults: defaults).lensHeight, lead)
    XCTAssertEqual(StrikeMonitor(close: true, defaults: defaults).lensCM, 120)
    XCTAssertEqual(SideLensHeight.load(.trail, defaults: defaults), trail)
    XCTAssertEqual(defaults.double(forKey: PortraitLensHeight.key), 3.5)
    for bad in ["", "12", "-3", "3.1234", "3ft", "NaN", "infinity", "1.2.3"] {
      XCTAssertNil(SideLensHeight(bad, position: .trail))
      XCTAssertNil(SideLensHeight(bad, position: .lead))
    }
    XCTAssertNil(SideLensHeight("1.5", position: .lead))
    XCTAssertNil(SideLensHeight("6", position: .trail))
    XCTAssertNil(SideLensHeight("3.5", position: .behind))
    XCTAssertEqual(SideLensHeight("5.25", position: .trail)?.centimeters, 160)
    XCTAssertEqual(SideLensHeight("8.2", position: .lead)?.centimeters, 250)
  }

  @MainActor func testTrailCannotReuseAimAfterFlippingThePhone() {
    let session = Session()
    session.demo = false
    let point = Pixel(300, 360)
    let correct = V3(0, 0.8, -0.6)
    let reversed = V3(0, -0.8, -0.6)
    session.updateTrailPose(reversed)
    XCTAssertTrue(session.trailMountIssue?.contains("top edge") == true)
    session.beginTrailAim(point)
    XCTAssertNil(session.calibration.matStart)
    session.updateTrailPose(correct)
    session.beginTrailAim(point)
    session.updateTrailPose(V3(0.005, 0.8, -0.6))
    XCTAssertEqual(session.calibration.matStart, point)
    session.updateTrailPose(reversed)
    session.updateTrailPose(correct)
    XCTAssertNil(session.calibration.matStart)
    XCTAssertNil(session.trailMountIssue)
  }

  @MainActor func testMountLevelFollowsEachLiveGate() {
    func lead(_ tilt: Double, _ roll: Double) -> MountLevel? {
      MountLevel(pose: SIMD2(tilt, roll), close: false)
    }
    XCTAssertNil(MountLevel(pose: nil, close: false))
    XCTAssertNil(lead(.nan, 0))
    XCTAssertNil(MountLevel(trailUp: .zero))
    XCTAssertEqual(lead(45.3, 9.1)?.correction, .left)
    XCTAssertEqual(lead(45.3, -9.1)?.correction, .right)
    XCTAssertEqual(lead(45.3, 179)?.correction, .rotate)
    XCTAssertEqual(lead(44.99, 0)?.correction, .down)
    XCTAssertEqual(lead(75.01, 0)?.correction, .up)
    XCTAssertEqual(lead(45, 1.5)?.correction, .steady)
    XCTAssertEqual(lead(75, -1.5)?.correction, .steady)
    XCTAssertEqual(lead(45.3, 1.51)?.correction, .left)
    XCTAssertEqual(MountLevel(pose: SIMD2(45.3, 0), close: true)?.correction, .down)
    XCTAssertEqual(MountLevel(pose: SIMD2(52, 0), close: true)?.correction, .steady)
    XCTAssertEqual(MountLevel(pose: SIMD2(56, 0), close: true)?.correction, .up)
    XCTAssertEqual(MountLevel(trailUp: V3(0, -1, 0))?.correction, .rotate)
    XCTAssertEqual(MountLevel(trailUp: V3(0, 0.6, -0.8))?.correction, .up)
    XCTAssertEqual(MountLevel(trailUp: V3(0.25, 0.96, 0))?.correction, .left)
    XCTAssertEqual(MountLevel(trailUp: V3(-0.25, 0.96, 0))?.correction, .right)
    XCTAssertEqual(MountLevel(trailUp: V3(0, 0.91, -0.41))?.correction, .steady)
  }

  @MainActor func testRenderHorizontalMountInstructions() throws {
    for (name, tilt, roll) in [("left", 45.3, 9.1), ("right", 45.3, -9.1),
      ("down", 24.0, 0.3), ("level", 45.3, 0.1), ("rotate", 45.3, 180.0)]
    {
      let guide = StereoMountGuide(
        level: MountLevel(pose: SIMD2(tilt, roll), close: false), checking: false, retry: false)
        .frame(width: 400, height: 225).background(Color(white: 0.25))
      let renderer = ImageRenderer(content: guide)
      renderer.scale = 2
      let image = try XCTUnwrap(renderer.uiImage)
      XCTAssertEqual(image.size, CGSize(width: 400, height: 225))
      let attachment = XCTAttachment(image: image)
      attachment.name = "mount-" + name
      attachment.lifetime = .keepAlways
      add(attachment)
    }
  }

  @MainActor func testLeadGuidanceCorrectsBothAxesWithoutChangingTheMountLimits() throws {
    let monitor = StrikeMonitor()
    monitor.observePose(tilt: 45.3, roll: 9.1)
    XCTAssertTrue(monitor.showMountGuide)
    XCTAssertEqual(monitor.mountLevel?.correction, .left)
    let left = try XCTUnwrap(monitor.mountIssue)
    XCTAssertTrue(left.contains("Tilt 45.3° in range"))
    XCTAssertTrue(left.contains("Raise left end"))
    XCTAssertTrue(left.contains("+9.1°"))
    monitor.observePose(tilt: 45.3, roll: 0)
    XCTAssertNil(monitor.mountIssue)
    XCTAssertEqual(monitor.mountLevel?.correction, .steady)
    monitor.useManualHeight()
    XCTAssertFalse(monitor.showMountGuide)
    monitor.observePose(tilt: 38.98, roll: 5.28)
    let shallow = try XCTUnwrap(monitor.mountIssue)
    XCTAssertTrue(shallow.contains("Tilt down to 47°"))
    XCTAssertTrue(shallow.contains("39.0°"))
    XCTAssertTrue(shallow.contains("roll to 0°"))
    XCTAssertTrue(shallow.contains("+5.3°"))
    XCTAssertEqual(shallow.split(separator: "\n").count, 2)
    monitor.observePose(tilt: 80, roll: -3.2)
    let steep = try XCTUnwrap(monitor.mountIssue)
    XCTAssertTrue(steep.contains("Reduce tilt to 47°"))
    XCTAssertTrue(steep.contains("80.0°"))
    XCTAssertTrue(steep.contains("Raise right end"))
    XCTAssertTrue(steep.contains("-3.2°"))
    for (tilt, roll) in [(45.0, -1.5), (75.0, 1.5)] {
      monitor.observePose(tilt: tilt, roll: roll)
      XCTAssertNil(monitor.mountIssue)
    }
    for (tilt, roll, reading) in [
      (44.99, 0.0, "<45.0°"), (75.01, 0.0, ">75.0°"), (58.0, 1.51, ">+1.5°"), (58.0, -1.51, "<-1.5°"),
    ] {
      monitor.observePose(tilt: tilt, roll: roll)
      XCTAssertTrue(monitor.mountIssue?.contains(reading) == true)
    }
    let close = StrikeMonitor(close: true)
    close.observePose(tilt: 39, roll: 5)
    XCTAssertTrue(close.mountIssue?.contains("52°") == true)
  }

  @MainActor func testLeadScoringIssueSeparatesShotLabFromScoredGames() throws {
    let blocked = try XCTUnwrap(StrikeView.scoringIssue(missingSpinModel: true, shotLab: false, close: false))
    XCTAssertTrue(blocked.contains("Asymmetric dots"))
    XCTAssertTrue(blocked.contains("Shot Lab"))
    XCTAssertNil(StrikeView.scoringIssue(missingSpinModel: true, shotLab: true, close: false))
    XCTAssertNil(StrikeView.scoringIssue(missingSpinModel: false, shotLab: false, close: false))
    let close = try XCTUnwrap(StrikeView.scoringIssue(missingSpinModel: true, shotLab: false, close: true))
    XCTAssertFalse(close.contains("Asymmetric dots"))
    let detector = try XCTUnwrap(StrikeView.scoringIssue(missingSpinModel: false,
      shotLab: false, close: false, missingMainDetector: true))
    XCTAssertTrue(detector.contains("Main ball detector"))
    XCTAssertNil(StrikeView.scoringIssue(missingSpinModel: false,
      shotLab: true, close: false, missingMainDetector: true))
    XCTAssertNil(StrikeView.scoringIssue(missingSpinModel: false,
      shotLab: false, close: true, missingMainDetector: true))
  }

  @MainActor func testLeadExplainsResetAfterMotionUntilTheBoxIsPlacedAgain() throws {
    let name = UUID().uuidString
    let defaults = try XCTUnwrap(UserDefaults(suiteName: name))
    defer { defaults.removePersistentDomain(forName: name) }
    let monitor = StrikeMonitor(defaults: defaults)
    monitor.setLensHeight(try XCTUnwrap(SideLensHeight("5", position: .lead)))
    monitor.observePose(tilt: 58, roll: 0)
    monitor.mark(CGPoint(x: 400, y: 300))
    monitor.toggleAim()
    monitor.mark(CGPoint(x: 300, y: 270))
    monitor.mark(CGPoint(x: 620, y: 270))
    monitor.observePose(tilt: 59, roll: 0.5)
    XCTAssertNotNil(monitor.target)
    monitor.observePose(tilt: 39, roll: 5.3)
    XCTAssertNil(monitor.target)
    XCTAssertEqual(monitor.zoneCenter, CGPoint(x: 355, y: 329))
    XCTAssertEqual(monitor.guidance, monitor.mountIssue)
    monitor.observePose(tilt: 58, roll: 0)
    XCTAssertTrue(monitor.guidance.contains("Phone moved"))
    XCTAssertTrue(monitor.guidance.contains("box"))
    XCTAssertTrue(monitor.guidance.contains("aim"))
    XCTAssertFalse(monitor.canStart)
    monitor.mark(CGPoint(x: 400, y: 300))
    XCTAssertFalse(monitor.guidance.contains("Phone moved"))
  }

  @MainActor func testLeadChecksBothMarksAndDiscardsAFlippedSetup() {
    let monitor = StrikeMonitor()
    let near = CGPoint(x: 660, y: 310)
    let far = CGPoint(x: 320, y: 285)
    monitor.observePose(tilt: 58, roll: 180)
    XCTAssertTrue(monitor.mountIssue?.contains("top edge") == true)
    monitor.mark(near)
    XCTAssertEqual(monitor.zoneCenter, CGPoint(x: 355, y: 329))
    monitor.observePose(tilt: 58, roll: 0)
    monitor.toggleAim()
    monitor.mark(near)
    monitor.observePose(tilt: 58, roll: 1.8)
    monitor.mark(far)
    XCTAssertNil(monitor.target)
    monitor.observePose(tilt: 58, roll: 0.3)
    monitor.mark(far)
    XCTAssertEqual(monitor.target, far)
    XCTAssertEqual(monitor.direction, -1)
    monitor.observePose(tilt: 58, roll: -179)
    XCTAssertNil(monitor.firstMark)
    XCTAssertNil(monitor.target)
    XCTAssertEqual(monitor.direction, 1)
    XCTAssertEqual(monitor.zoneCenter, CGPoint(x: 355, y: 329))
    monitor.observePose(tilt: 58, roll: 0)
    XCTAssertFalse(monitor.canStart)
    monitor.toggleAim()
    monitor.mark(near)
    monitor.observePose(tilt: 50, roll: 0)
    XCTAssertNil(monitor.firstMark)
    XCTAssertFalse(monitor.marking)
  }

  @MainActor func testLeadUndoClearsInvalidLineAndRequiresLiveGeometry() throws {
    let name = UUID().uuidString
    let defaults = try XCTUnwrap(UserDefaults(suiteName: name))
    defer { defaults.removePersistentDomain(forName: name) }
    let monitor = StrikeMonitor(defaults: defaults)
    XCTAssertFalse(monitor.canStart)
    monitor.setLensHeight(try XCTUnwrap(SideLensHeight("5", position: .lead)))
    monitor.observePose(tilt: 58, roll: 0)
    monitor.toggleAim()
    monitor.mark(CGPoint(x: 250, y: 320))
    monitor.mark(CGPoint(x: 253, y: 321))
    XCTAssertNotNil(monitor.markError)
    monitor.undoAim()
    XCTAssertNil(monitor.firstMark)
    XCTAssertNil(monitor.markError)
    monitor.mark(CGPoint(x: 300, y: 270))
    monitor.mark(CGPoint(x: 620, y: 270))
    XCTAssertNotNil(monitor.target)
    XCTAssertFalse(monitor.canStart, "A marked line alone cannot stand in for camera data")
  }
}
