import XCTest
import simd

@testable import SwingScope

final class MatScanTests: XCTestCase {
  private let up = V3(-1, 0, 0)
  private let a = SIMD3<Float>(0.25, 0, -2)
  private let b = SIMD3<Float>(0.25, 0, -4)

  /// Portrait rear sensor, one metre above the mat, initially looking down world -Z.
  private func camera(_ x: Float = 0, pitch: Float = 0) -> simd_float4x4 {
    let c = cos(pitch)
    let s = sin(pitch)
    return simd_float4x4(
      columns: (
        SIMD4(0, -c, s, 0), SIMD4(1, 0, 0, 0), SIMD4(0, s, c, 0), SIMD4(x, 1, 0, 1)
      ))
  }

  func testMotionBaselineUsesTheNearestSteadyReadingInSensorAxes() throws {
    for gravity in [V3(0, -1, 0), V3(-0.8, 0, -0.6)] {
      var samples = MatScanMotion()
      for time in [9.90, 9.94, 9.98, 10.009, 10.04] {
        samples.observe(gravity: gravity, time: time)
      }
      let reading = try XCTUnwrap(samples.reference(at: 10))
      XCTAssertEqual(reading.time, 10.009)
      XCTAssertLessThan(simd_distance(reading.up, V3(gravity.y, -gravity.x, gravity.z)), 1e-9)
      XCTAssertNil(samples.reference(at: 10.11))  // Even the nearest reading is stale.
      XCTAssertNil(samples.reference(at: 9.80))   // All readings postdate the exposure.
    }
  }

  func testMotionBaselineRejectsRepeatedMissingAndUnsteadyReadings() {
    let g = V3(0, -1, 0)
    var samples = MatScanMotion()
    for time in [1.0, 1.0, 1.06, 1.06] { samples.observe(gravity: g, time: time) }
    XCTAssertNil(samples.reference(at: 1.06))
    samples.observe(gravity: V3(0, -1, 0.02), time: 1.08)
    samples.observe(gravity: g, time: 1.10)
    XCTAssertNil(samples.reference(at: 1.10))
    for time in [1.3, 1.34, 1.37] { samples.observe(gravity: g, time: time) }
    XCTAssertNotNil(samples.reference(at: 1.37))
    samples.observe(gravity: .zero, time: 1.38)
    XCTAssertNil(samples.reference(at: 1.38))
  }

  @MainActor func testMotionRemainsSeparateFromARAfterConsumingImage() throws {
    let scan = try XCTUnwrap(MatScanSnapshot(camera: camera(), a: a))
    let sensor = simd_normalize(V3(-1, 0.014, 0))
    var image = MatScanImage(width: 1, height: 1, luma: [0], intrinsics: matrix_identity_float3x3,
      time: 5, motionUp: sensor, motionTime: 4.99)
    let mounted = scan.withReference(image)
    XCTAssertNotNil(mounted.takeReference())
    XCTAssertNil(mounted.takeReference())
    XCTAssertEqual(mounted.motionUp, sensor)
    XCTAssertEqual(mounted.sensorUp, scan.sensorUp)
    image.motionTime = 4.94
    XCTAssertNil(scan.withReference(image).motionUp)
    image.motionTime = 5.01
    image.motionUp = .zero
    XCTAssertNil(scan.withReference(image).motionUp)
  }

  func testRawSensorAxesAndFreshFocalLength() throws {
    let scan = try XCTUnwrap(MatScanSnapshot(camera: camera(), a: a, b: b))
    XCTAssertEqual(scan.heightMeters, 1, accuracy: 1e-6)
    let view = try XCTUnwrap(scan.projection(focal: 680, up: up))
    XCTAssertEqual(view.a, Pixel(819.5, 184.5))
    XCTAssertEqual(view.b, Pixel(649.5, 227.0))
    XCTAssertFalse(view.moved)
    let other = try XCTUnwrap(scan.projection(focal: 600, up: up))
    XCTAssertEqual(other.a, Pixel(779.5, 194.5))
    let errors = try XCTUnwrap(view.residuals(a: Pixel(822.5, 188.5), b: view.b))
    XCTAssertEqual(errors.a, 5)
    XCTAssertEqual(errors.b, 0)
    let reversed = try XCTUnwrap(view.residuals(a: view.b, b: view.a))
    XCTAssertGreaterThan(reversed.a, 170)
    XCTAssertNil(view.residuals(a: .init(-1, 0), b: view.b))
    XCTAssertNil(view.residuals(a: .init(.nan, 10), b: view.b))
    XCTAssertNil(view.residuals(a: view.a, b: view.a))
  }

  func testFarLandmarksCanBeTooCloseInTheMountedView() throws {
    let near = SIMD3<Float>(0, 0, -3.6)
    let far = SIMD3<Float>(0, 0, -4.01)
    let scan = try XCTUnwrap(MatScanSnapshot(camera: camera(), a: near, b: far))
    // Physically over 40 cm apart, but only 19.3 pixels apart at this distance.
    XCTAssertNil(scan.projection(focal: 680, up: up))
    let wider = try XCTUnwrap(MatScanSnapshot(camera: camera(), a: near, b: SIMD3(0, 0, -5)))
    XCTAssertNotNil(wider.projection(focal: 680, up: up))
  }

  func testPitchAndTranslationAreInCameraSpace() throws {
    let scan = try XCTUnwrap(MatScanSnapshot(camera: camera(0.25, pitch: atan(0.5)), a: a, b: b))
    let pitched = simd_normalize(V3(-1, 0, -0.5))
    let view = try XCTUnwrap(scan.projection(focal: 680, up: pitched))
    // Point A is on the optical axis. With the camera 25 cm farther right
    // the B mark stays horizontally centered in the upright preview too.
    XCTAssertEqual(view.a.x, 479.5, accuracy: 0.001)
    XCTAssertEqual(view.a.y, 269.5, accuracy: 0.001)
    XCTAssertEqual(view.b.y, 269.5, accuracy: 0.001)
    XCTAssertLessThan(view.b.x, view.a.x)
    XCTAssertFalse(view.moved)
    let drift = try XCTUnwrap(scan.projection(focal: 680, up: up))
    XCTAssertTrue(drift.moved)
    XCTAssertEqual(drift.tiltErrorDegrees, 26.565, accuracy: 0.001)
  }

  func testRejectsInvalidLandmarksTransformsAndProjection() throws {
    var broken = camera()
    broken.columns.2.z = -1
    XCTAssertNil(MatScanSnapshot(camera: broken, a: a, b: b))
    broken.columns.2.z = .nan
    XCTAssertNil(MatScanSnapshot(camera: broken, a: a, b: b))
    XCTAssertNil(MatScanSnapshot(camera: matrix_identity_float4x4, a: a, b: b))
    for bad in [a, SIMD3(0, 0.04, -4), SIMD3(0, 0, 1), SIMD3(.nan, 0, -4)] {
      XCTAssertNil(MatScanSnapshot(camera: camera(), a: a, b: bad))
    }
    let scan = try XCTUnwrap(MatScanSnapshot(camera: camera(), a: a, b: b))
    XCTAssertNil(scan.projection(focal: 1200, up: up))  // Near marker outside new crop.
    XCTAssertNil(scan.projection(focal: .nan, up: up))
    XCTAssertNil(scan.projection(focal: 680, up: .zero))
    XCTAssertNil(scan.projection(focal: 680, up: V3(-1, 0, .infinity)))
  }

  private func settled() -> MatScanTracker {
    var tracker = MatScanTracker()
    tracker.observe(camera: camera(-0.3), time: 1, normal: true, a: nil, b: nil)
    for i in 1...9 {
      tracker.observe(camera: camera(), time: 1 + Double(i) / 10, normal: true, a: a, b: b)
    }
    return tracker
  }

  func testRequiresSweepAndFreshSteadyMount() {
    var tracker = MatScanTracker()
    for i in 0...10 {
      let pose = camera(pitch: 0.01 * Float(i))
      tracker.observe(camera: pose, time: Double(i) / 10, normal: true, a: a, b: b)
    }
    XCTAssertEqual(tracker.sweepProgress, 0)
    XCTAssertNil(tracker.snapshot(now: 1))
    tracker = settled()
    XCTAssertEqual(tracker.sweepProgress, 1)
    XCTAssertEqual(tracker.stillProgress, 1)
    XCTAssertNotNil(tracker.snapshot(now: 2))
    XCTAssertNil(tracker.snapshot(now: 2.21))
    XCTAssertNil(tracker.snapshot(now: 1.85))
  }

  func testFloatRoundoffKeepsTheSelectedSurfaceThroughSweepAndHold() throws {
    var tracker = MatScanTracker()
    var continuity = MatScanContinuity()
    for frame in 0...18 {
      let time = 10 + Double(frame) / 10
      var pose = camera(min(0, Float(frame - 10) * 0.03))
      // A rigid view transform inverted in Float need not have an exact last row.
      pose.columns.3.w = frame.isMultiple(of: 2) ? Float(1).nextDown : Float(1).nextUp
      if frame > 5 { pose.columns.1.w = -Float.ulpOfOne }
      XCTAssertEqual(continuity.step(time: time, camera: pose, tracking: true), .accept)
      guard tracker.observe(camera: pose, time: time, normal: true, a: a) else {
        return XCTFail("A rounding difference cleared the scan at frame \(frame)")
      }
    }
    XCTAssertEqual(tracker.sweepProgress, 1)
    let scan = try XCTUnwrap(tracker.snapshot(now: 11.8))
    XCTAssertEqual(scan.heightMeters, 1, accuracy: 1e-6)
  }

  func testInvalidPosePausesBeforeProjectionAndRequiresAnotherHold() {
    var tracker = settled()
    var continuity = MatScanContinuity()
    var invalid = camera()
    invalid.columns.3.w = 0.98
    XCTAssertEqual(continuity.step(time: 1.9, camera: camera(), tracking: true), .accept)
    XCTAssertEqual(continuity.step(time: 2, camera: invalid, tracking: true), .pause)
    tracker.pause()
    XCTAssertEqual(tracker.sweepProgress, 1)
    XCTAssertNil(tracker.snapshot(now: 2))
    for frame in 1...8 {
      let time = 2 + Double(frame) / 10
      XCTAssertEqual(continuity.step(time: time, camera: camera(), tracking: true), .accept)
      XCTAssertTrue(tracker.observe(camera: camera(), time: time, normal: true, a: a, b: b))
      if frame <= 6 { XCTAssertNil(tracker.snapshot(now: time)) }
    }
    XCTAssertNotNil(tracker.snapshot(now: 2.8))
    XCTAssertEqual(continuity.step(time: 3, camera: invalid, tracking: true), .pause)
    XCTAssertEqual(continuity.step(time: 4.31, camera: invalid, tracking: true), .reset)
  }

  func testNonAffineOrNonfiniteCameraCannotAuthorizeHandoff() {
    for column in 0..<4 {
      for delta in [Float(0.001), -0.001, .nan, .infinity] {
        var pose = camera()
        pose[column].w += delta
        XCTAssertNil(MatScanSnapshot(camera: pose, a: a))
        var tracker = settled()
        XCTAssertFalse(tracker.observe(camera: pose, time: 2, normal: true, a: a, b: b))
        XCTAssertNil(tracker.snapshot(now: 2))
      }
    }
  }

  func testDropoutOrMotionRequiresAnotherHold() {
    let changes: [(simd_float4x4, SIMD3<Float>?)] = [
      (camera(0.03), a), (camera(pitch: 0.02), a),
      (camera(), a + SIMD3(0.02, 0, 0)), (camera(), nil),
    ]
    for (pose, near) in changes {
      var tracker = settled()
      XCTAssertTrue(tracker.observe(camera: pose, time: 2, normal: true, a: near, b: b))
      XCTAssertEqual(tracker.stillProgress, 0)
      XCTAssertEqual(tracker.sweepProgress, 1)
      XCTAssertNil(tracker.snapshot(now: 2))
    }
  }

  func testTimeDiscontinuitiesAndTrackingLossDiscardTheSweep() {
    for (time, normal) in [
      (2.0, false), (1.9, true), (1.8, true), (2.31, true), (Double.nan, true),
    ] {
      var tracker = settled()
      XCTAssertFalse(tracker.observe(camera: camera(), time: time, normal: normal, a: a, b: b))
      XCTAssertEqual(tracker.sweepProgress, 0)
      XCTAssertNil(tracker.snapshot(now: 2))
    }
  }

  func testBriefLossRetainsSweepButRequiresFreshSteadyMount() {
    var tracker = settled()
    var continuity = MatScanContinuity()
    XCTAssertEqual(continuity.step(time: 1.9, valid: true), .accept)
    XCTAssertEqual(continuity.step(time: 2, valid: false), .pause)
    tracker.pause()
    XCTAssertEqual(tracker.sweepProgress, 1)
    XCTAssertEqual(tracker.stillProgress, 0)
    XCTAssertNil(tracker.snapshot(now: 2))
    for i in 0...7 {
      let time = 2.1 + Double(i) / 10
      XCTAssertEqual(continuity.step(time: time, valid: true), .accept)
      XCTAssertTrue(tracker.observe(camera: camera(), time: time, normal: true, a: a, b: b))
      if i < 6 { XCTAssertNil(tracker.snapshot(now: time)) }
    }
    XCTAssertNotNil(tracker.snapshot(now: 2.8))
  }

  func testCallbackGapPausesOnceAndRetainsPartialBaseline() {
    var tracker = MatScanTracker()
    var continuity = MatScanContinuity()
    for (time, x) in [(0.0, Float(0)), (0.1, Float(0.125))] {
      XCTAssertEqual(continuity.step(time: time, valid: true), .accept)
      tracker.observe(camera: camera(x), time: time, normal: true, a: nil)
    }
    XCTAssertEqual(continuity.step(time: 0.46, valid: true), .pause)
    tracker.pause()
    XCTAssertEqual(tracker.sweepProgress, 0.5)
    XCTAssertEqual(continuity.step(time: 0.56, valid: true), .accept)
    XCTAssertTrue(tracker.observe(camera: camera(0.25), time: 0.56, normal: true, a: a))
    XCTAssertEqual(tracker.sweepProgress, 1)
    XCTAssertNil(tracker.snapshot(now: 0.56))
  }

  func testLongLossOrChangedWorldResetsOnceAndRecovers() {
    var continuity = MatScanContinuity()
    XCTAssertEqual(continuity.step(time: 1, valid: true), .accept)
    XCTAssertEqual(continuity.step(time: 1.2, valid: false), .pause)
    XCTAssertEqual(continuity.step(time: 2.5, valid: false), .pause)
    XCTAssertEqual(continuity.step(time: 2.51, valid: false), .reset)
    XCTAssertEqual(continuity.step(time: 5, valid: false), .pause)
    XCTAssertEqual(continuity.step(time: 6, valid: true), .accept)
    XCTAssertEqual(continuity.step(time: 8, valid: true), .reset)
    XCTAssertEqual(continuity.step(time: 8.1, valid: true), .accept)
    XCTAssertEqual(continuity.step(time: 8.2, valid: false, hardLoss: true), .reset)
    XCTAssertEqual(continuity.step(time: 8.3, valid: false, hardLoss: true), .pause)
    XCTAssertEqual(continuity.step(time: 8.4, valid: true), .accept)
    XCTAssertEqual(continuity.step(time: 8.3, valid: true), .reset)
    XCTAssertEqual(continuity.step(time: 8.5, valid: true), .accept)
    XCTAssertEqual(continuity.step(time: .nan, valid: true), .reset)
    XCTAssertEqual(continuity.step(time: .infinity, valid: true), .pause)
    XCTAssertEqual(continuity.step(time: 0, valid: true), .accept)
  }

  func testRepeatedShortLossesNeverCompleteAHold() {
    var tracker = settled()
    var continuity = MatScanContinuity()
    XCTAssertEqual(continuity.step(time: 1, valid: true), .accept)
    XCTAssertEqual(continuity.step(time: 1.35, valid: true), .accept)
    XCTAssertEqual(continuity.step(time: 1.65, valid: true), .accept)
    XCTAssertEqual(continuity.step(time: 1.9, valid: true), .accept)
    for i in 0..<40 {
      let time = 2 + Double(i) / 10
      let valid = !i.isMultiple(of: 5)
      XCTAssertEqual(continuity.step(time: time, valid: valid), valid ? .accept : .pause)
      if valid {
        XCTAssertTrue(tracker.observe(camera: camera(), time: time, normal: true, a: a, b: b))
      } else {
        tracker.pause()
      }
      XCTAssertEqual(tracker.sweepProgress, 1)
      XCTAssertNil(tracker.snapshot(now: time))
    }
  }

  func testSideControlsRequireSustainedRotationAwayFromDiagonal() {
    var rotation = MatScanRotation()
    XCTAssertFalse(rotation.sideways(upX: -1, upY: 0, time: 0))
    XCTAssertFalse(rotation.sideways(upX: 0, upY: 1, time: 0.1))
    XCTAssertFalse(rotation.sideways(upX: -0.7, upY: 0.71, time: 0.2))
    // A steep Lead camera has little vertical gravity left in the image.
    XCTAssertFalse(rotation.sideways(upX: 0, upY: 0.26, time: 0.3))
    XCTAssertTrue(rotation.sideways(upX: 0, upY: 0.26, time: 0.51))
    for i in 6...20 {
      let y = i.isMultiple(of: 2) ? 0.71 : 0.69
      XCTAssertTrue(rotation.sideways(upX: -0.7, upY: y, time: Double(i) / 10))
    }
    XCTAssertTrue(rotation.sideways(upX: -1, upY: 0, time: 2.1))
    XCTAssertTrue(rotation.sideways(upX: -0.01, upY: 0, time: 2.2))
    XCTAssertTrue(rotation.sideways(upX: -1, upY: 0, time: 2.3))
    XCTAssertTrue(rotation.sideways(upX: -1, upY: 0, time: 2.8))
    XCTAssertFalse(rotation.sideways(upX: -1, upY: 0, time: 3.1))
  }

  func testCloseAndStandardTrailPromptForTheirOwnMount() {
    let trail = MatScanPosition.trail
    XCTAssertNil(trail.mountIssue(camera: landscape(25), a: a, closeTrail: false))
    XCTAssertNotNil(trail.mountIssue(camera: landscape(25), a: a, closeTrail: true))
    XCTAssertNil(trail.mountIssue(camera: landscape(52.38), a: a, closeTrail: true))
    XCTAssertNotNil(trail.mountIssue(camera: landscape(52.38), a: a, closeTrail: false))
  }

  private func landscape(_ degrees: Float, roll: Float = 0) -> simd_float4x4 {
    let angle = degrees * .pi / 180
    let lean = roll * .pi / 180
    let back = SIMD4<Float>(0, sin(angle), cos(angle), 0)
    let right = SIMD4<Float>(1, 0, 0, 0)
    let top = SIMD4<Float>(0, cos(angle), -sin(angle), 0)
    return simd_float4x4(
      columns: (
        right * cos(lean) + top * sin(lean), top * cos(lean) - right * sin(lean),
        back, SIMD4(0, 1, 0, 1)
      ))
  }

  private func tilted(_ degrees: Double) -> V3 {
    let angle = degrees * .pi / 180
    return V3(0, cos(angle), -sin(angle))
  }

  func testPlaneOnlyCanLeaveTheViewAndCannotFurnishAnAimLine() throws {
    let offscreen = SIMD3<Float>(5, 0.1, 5)
    let scan = try XCTUnwrap(MatScanSnapshot(camera: camera(), a: offscreen))
    XCTAssertEqual(scan.position, .behind)
    XCTAssertFalse(scan.hasPair)
    XCTAssertEqual(scan.heightMeters, 0.9, accuracy: 1e-6)
    XCTAssertNil(scan.projection(focal: 680, up: up))
    XCTAssertEqual(scan.features(up: up)?["scanHasPair"], 0)
    let pair = try XCTUnwrap(MatScanSnapshot(camera: camera(), a: a, b: b))
    XCTAssertTrue(pair.hasPair)
    XCTAssertEqual(pair.features(up: up)?["scanHasPair"], 1)
    XCTAssertNil(MatScanSnapshot(camera: landscape(25), a: a, b: b, position: .trail))
    XCTAssertNil(MatScanSnapshot(camera: camera(), a: SIMD3(.nan, 0, 1)))
    XCTAssertNil(MatScanSnapshot(camera: camera(), a: SIMD3(0, 0.9, 1)))
  }

  func testAllMountsAcceptFrontToBackSweepAndSteadyPlane() throws {
    let cases: [(MatScanPosition, simd_float4x4, V3)] = [
      (.behind, camera(), up), (.trail, landscape(25), tilted(25)),
      (.trail, landscape(52.38), tilted(52.38)), (.lead, landscape(45), tilted(45)),
      (.lead, landscape(75), tilted(75)),
    ]
    for (position, mounted, current) in cases {
      var tracker = MatScanTracker()
      for frame in 0...16 {
        var moving = mounted
        moving.columns.3.z = Float(max(0, 6 - frame)) * 0.05
        let ground = SIMD3<Float>(0, 0, frame.isMultiple(of: 2) ? -2 : 5)
        XCTAssertTrue(
          tracker.observe(
            camera: moving, time: Double(frame) / 10,
            normal: true, a: ground, position: position))
      }
      let result = try XCTUnwrap(tracker.snapshot(now: 1.65), position.rawValue)
      XCTAssertEqual(result.position, position)
      XCTAssertFalse(result.hasPair)
      XCTAssertNotNil(result.features(up: current))
      XCTAssertNil(position.mountIssue(camera: mounted, a: a))
    }
  }

  func testWrongOrientationHeightAndLeadAngleDoNotAuthorizeMount() throws {
    for (position, pose) in [
      (MatScanPosition.behind, landscape(25)), (.trail, camera()), (.trail, landscape(70)),
      (.lead, camera()), (.lead, landscape(44)), (.lead, landscape(76)),
      (.lead, landscape(58, roll: 1.6)), (.lead, landscape(58, roll: 180)),
      (.trail, landscape(52.38, roll: 3)),
    ] {
      XCTAssertNotNil(position.mountIssue(camera: pose, a: a))
      XCTAssertNil(MatScanSnapshot(camera: pose, a: a, position: position))
    }
    let pose = landscape(58, roll: -1.4)
    let scan = try XCTUnwrap(MatScanSnapshot(camera: pose, a: a, position: .lead))
    let current = V3(Double(pose.columns.0.y), Double(pose.columns.1.y), -Double(pose.columns.2.y))
    let values = try XCTUnwrap(scan.features(up: current))
    XCTAssertEqual(try XCTUnwrap(values["scanRollDeg"]), -1.4, accuracy: 0.001)
    XCTAssertEqual(try XCTUnwrap(values["scanTiltDeg"]), 58, accuracy: 0.001)
    XCTAssertNil(scan.features(up: -current))
    XCTAssertNil(scan.features(up: .zero))
    XCTAssertNil(scan.features(up: V3(0, .nan, 0)))
    XCTAssertNil(MatScanSnapshot(camera: pose, a: SIMD3(0, 0.6, 0), position: .lead))
  }

  func testYawAndVerticalMotionDoNotCountAsTravel() {
    var tracker = MatScanTracker()
    for i in 0...30 {
      let yaw = simd_quatf(angle: Float(i) / 10, axis: SIMD3(0, 1, 0))
      var pose = simd_float4x4(yaw) * camera()
      pose.columns.3 = SIMD4(2, 1 + Float(i) / 50, -1, 1)
      tracker.observe(camera: pose, time: Double(i) / 10, normal: true, a: a)
    }
    XCTAssertEqual(tracker.sweepProgress, 0)
    XCTAssertNil(tracker.snapshot(now: 3))
    var pair = settled()
    pair.observe(camera: camera(), time: 2, normal: true, a: a)
    XCTAssertNil(pair.snapshot(now: 2))
    XCTAssertFalse(
      pair.observe(camera: landscape(25), time: 2.1, normal: true, a: a, position: .trail))
    XCTAssertEqual(pair.sweepProgress, 0)
  }

  func testFeaturesRecheckOriginalGravityAndExcludeWorldCoordinates() throws {
    let scan = try XCTUnwrap(MatScanSnapshot(camera: landscape(25), a: a, position: .trail))
    let values = try XCTUnwrap(scan.features(up: tilted(26.5)))
    XCTAssertEqual(
      Set(values.keys),
      [
        "scanVersion", "scanHeightM", "scanPosition", "scanUpX", "scanUpY", "scanUpZ",
        "scanTiltDeg", "scanRollDeg", "scanGravityErrorDeg", "scanHasPair",
      ])
    XCTAssertEqual(values["scanVersion"], 1)
    XCTAssertEqual(values["scanPosition"], 1)
    XCTAssertEqual(values["scanHeightM"], 1)
    XCTAssertEqual(try XCTUnwrap(values["scanGravityErrorDeg"]), 1.5, accuracy: 0.001)
    let updated = try XCTUnwrap(
      MatScanSnapshot.validatedFeatures(values, position: .trail, up: tilted(26.9)))
    XCTAssertEqual(try XCTUnwrap(updated["scanGravityErrorDeg"]), 1.9, accuracy: 0.001)
    XCTAssertEqual(updated["scanUpZ"], values["scanUpZ"])
    XCTAssertNil(MatScanSnapshot.validatedFeatures(updated, position: .trail, up: tilted(27.1)))
    XCTAssertNil(MatScanSnapshot.validatedFeatures(values, position: .lead, up: tilted(25)))
    for (key, invalid) in [
      ("scanVersion", 2.0), ("scanUpY", Double.nan), ("scanHasPair", 1),
      ("scanTiltDeg", 0), ("scanHeightM", 2.5), ("worldX", 0), ("scanGravityErrorDeg", 100),
    ] {
      var corrupted = values
      corrupted[key] = invalid
      XCTAssertNil(MatScanSnapshot.validatedFeatures(corrupted, position: .trail, up: tilted(25)))
    }
  }

  #if targetEnvironment(simulator)
    func testBriefLossNeverFlashesAnEmptyGuideOrAuthorizesAStaleMeasurement() {
      var ui = MatScanFeedback()
      var sample = MatScanGuide()
      sample.meshes = [MatScanMesh()]
      sample.centered = true
      sample.sweep = 1
      sample.selected = true
      sample.ready = true
      sample.still = 1
      var visible = ui.present(sample, previous: MatScanGuide(), time: 0)
      var publications = 0
      for i in 1...60 {
        if let update = ui.pause(visible, time: Double(i) / 60, message: "Recovering") {
          publications += 1
          visible = update
        }
        XCTAssertTrue(visible.mounted)
        XCTAssertEqual(visible.meshes.count, 1)
        XCTAssertEqual(visible.sweep, 1)
        XCTAssertFalse(visible.ready)
        XCTAssertEqual(visible.still, 0)
      }
      XCTAssertLessThanOrEqual(publications, 2)
      XCTAssertEqual(visible.hint, "Recovering")
      sample.ready = false
      sample.still = 0
      for i in 1...6 {
        visible = ui.present(sample, previous: visible, time: 1 + Double(i) / 10)
      }
      XCTAssertNil(visible.issue)
      XCTAssertFalse(visible.ready)
    }

    func testGridAndCrosshairIgnoreSingleFrameMissesButExpire() {
      var ui = MatScanFeedback()
      var sample = MatScanGuide()
      sample.sweep = 1
      sample.meshes = [MatScanMesh()]
      sample.centered = true
      var visible = ui.present(sample, previous: MatScanGuide(), time: 0)
      let stableHint = visible.hint
      for i in 1...30 {
        var next = sample
        if i % 2 == 1 {
          next.meshes = []
          next.centered = false
        }
        visible = ui.present(next, previous: visible, time: Double(i) / 15)
        XCTAssertEqual(visible.meshes.count, 1)
        XCTAssertEqual(visible.hint, stableHint)
      }
      sample.meshes = []
      sample.centered = false
      visible = ui.present(sample, previous: visible, time: 2.5)
      XCTAssertTrue(visible.meshes.isEmpty)
      XCTAssertFalse(visible.centered)
    }

    func testMountWarningDoesNotBlinkAtTheRollLimit() {
      var ui = MatScanFeedback()
      var sample = MatScanGuide()
      sample.selected = true
      sample.sweep = 1
      var visible = sample
      for i in 0..<30 {
        sample.issue = i.isMultiple(of: 2) ? "Level the phone." : nil
        visible = ui.present(sample, previous: visible, time: Double(i) / 15)
        XCTAssertEqual(visible.hint, "Level the phone.")
        XCTAssertFalse(visible.ready)
      }
      visible = ui.present(sample, previous: visible, time: 2.4)
      XCTAssertNil(visible.issue)
      sample.issue = "Level the phone."
      visible = ui.present(sample, previous: visible, time: 2.5)
      sample.issue = nil
      sample.ready = true
      visible = ui.present(sample, previous: visible, time: 2.6)
      XCTAssertTrue(visible.ready)
      XCTAssertNil(visible.issue)
    }

    func testFloorGridKeepsItsPitchAsTheDetectedRoomGrows() {
      let narrow = MatScanMesh.gridLines(low: -2.7, high: 2.69, camera: 0)
      let wider = MatScanMesh.gridLines(low: -2.7, high: 2.71, camera: 0)
      XCTAssertGreaterThan(narrow.count, 25)
      XCTAssertTrue(Set(narrow).isSubset(of: Set(wider)))
      let huge = MatScanMesh.gridLines(low: -50, high: 100, camera: 12)
      XCTAssertLessThanOrEqual(huge.count, 61)
      XCTAssertTrue(huge.contains { abs($0 - 12) < 0.1 })
      XCTAssertTrue(MatScanMesh.gridLines(low: 0.01, high: 0.02, camera: 1).isEmpty)
    }

    func testComparisonFixtureUsesSameClockwiseSensorTransformAsBehind() throws {
      let scan = MatScanSnapshot.example
      let view = try XCTUnwrap(scan.projection(focal: 650, up: up))
      XCTAssertEqual(scan.heightMeters, 0.9144, accuracy: 0.0001)
      let expectedA = FullSwingViewpoint.trailArm.rawPoint(Pixel(0.4, 0.72))
      let expectedB = FullSwingViewpoint.trailArm.rawPoint(Pixel(0.54, 0.60))
      XCTAssertLessThan(view.a.distance(expectedA), 0.001)
      XCTAssertLessThan(view.b.distance(expectedB), 0.001)
    }
  #endif
}
