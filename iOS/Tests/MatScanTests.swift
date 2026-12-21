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

  #if targetEnvironment(simulator)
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
