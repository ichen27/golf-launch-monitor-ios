import XCTest
import simd

@testable import SwingScope

/// Synthetic camera projections exercise reconstruction without Vision models.
final class GolferTrackTests: XCTestCase {
  private typealias Joint = GolferTracker.Joint

  private func camera(portrait: Bool = false) -> SwingSpace {
    let up = portrait ? V3(-1, 0, 0) : V3(0, 1, 0)
    let origin = V3(0, 0, 3) - 0.95 * up
    return SwingSpace(fx: 690, fy: 684, cx: 473.5, cy: 264.5, up: up, height: 0.95,
      origin: origin, radius: radius, forward: V3(0, 0, 1), rest: origin + radius * up)
  }

  private func body(_ space: SwingSpace, scale: Double = 1.18, shift: Double = 0,
    lift: Double = 0, swing: Double = 0) throws -> [String: Joint] {
    var joints = [String: Joint]()
    let right = simd_cross(space.up, V3(0, 0, 1))
    for (side, sign) in [("left", -1.0), ("right", 1.0)] {
      func put(_ name: String, _ width: Double, _ height: Double, _ z: Double) throws {
        let point = space.origin + right * (width * sign + shift) + space.up * height + V3(0, 0, z)
        let pixel = try XCTUnwrap(space.project(point))
        joints[side + name] = Joint(pixel: pixel, depth: point.z * scale, confidence: 0.91)
      }
      try put("Ankle", 0.25, 0.08 + (sign > 0 ? lift : 0), 0.60)
      try put("Knee", 0.20, 0.50, 0.53)
      try put("Hip", 0.15, 0.93, 0.62)
      try put("Shoulder", 0.20, 1.47, 0.46)
      try put("Elbow", 0.19, 1.20, 0.35)
      try put("Wrist", 0.05, 1.00 + swing, 0.20)
    }
    return joints
  }

  func testUndoVisionRotationAndPixelCenters() throws {
    let p = try XCTUnwrap(GolferTracker.sensor(CGPoint(x: 0.25, y: 0.60), portrait: true))
    XCTAssertEqual(p.x, 383.5, accuracy: 1e-8)
    XCTAssertEqual(p.y, 404.5, accuracy: 1e-8)
    let q = try XCTUnwrap(GolferTracker.sensor(CGPoint(x: 0.40, y: 0.25), portrait: false))
    XCTAssertEqual(p, q)
    XCTAssertNil(GolferTracker.sensor(CGPoint(x: 0.5, y: 1.1), portrait: true))
  }

  func testAnkleAnchorRecoversScaleAndKeepsFootLift() throws {
    for portrait in [true, false] {
      let space = camera(portrait: portrait)
      let tracker = GolferTracker()
      tracker.observe(try body(space), time: -0.12, space: space)
      tracker.observe(try body(space, scale: 0.91), time: -0.06, space: space)
      tracker.observe(try body(space, lift: 0.08, swing: 0.05), time: 0.01, space: space)
      let frames = tracker.finish()
      XCTAssertEqual(frames.map(\.time), [-0.12, -0.06, 0.01])
      let final = try XCTUnwrap(frames.last)
      let ankle = try XCTUnwrap(final.joints["rightAnkle"])
      XCTAssertEqual(try XCTUnwrap(space.world(ankle.position)).z, 0.16, accuracy: 1e-8)
      let grip = try XCTUnwrap(final.grip)
      XCTAssertEqual(try XCTUnwrap(space.world(grip)).z, 1.05, accuracy: 1e-8)
      XCTAssertEqual(grip.z, 3.20, accuracy: 1e-8)
      let copy = try JSONDecoder().decode(GolferFrame.self, from: JSONEncoder().encode(final))
      XCTAssertEqual(try XCTUnwrap(copy.grip), grip)
      for point in copy.joints.values {
        XCTAssertEqual(point.time, final.time)
        XCTAssertLessThan(try XCTUnwrap(space.project(point.position)).distance(point.pixel), 1e-8)
      }
    }
  }

  func testOccludedJointsAreNotInvented() throws {
    let space = camera()
    let tracker = GolferTracker()
    var partial = try body(space)
    partial["leftAnkle"] = nil
    let hand = try XCTUnwrap(partial["leftWrist"])
    partial["leftWrist"] = Joint(pixel: hand.pixel, depth: hand.depth, confidence: 0.18)
    tracker.observe(partial, time: -0.15, space: space)
    tracker.observe(partial, time: -0.1, space: space)
    XCTAssertTrue(tracker.finish().isEmpty)
    tracker.observe(try body(space), time: -0.05, space: space)
    tracker.observe(try body(space), time: 0, space: space)
    let frames = tracker.finish()
    XCTAssertEqual(frames.count, 4)
    let frame = try XCTUnwrap(frames.first)
    XCTAssertNil(frame.joints["leftAnkle"])
    XCTAssertNil(frame.joints["leftWrist"])
    XCTAssertNil(frame.grip)
    XCTAssertNotNil(frame.joints["rightWrist"])
  }

  func testHiddenElbowCannotConnectADistantWrist() throws {
    let space = camera()
    let tracker = GolferTracker()
    var partial = try body(space)
    partial["leftElbow"] = nil
    partial["leftWrist"] = partial["leftAnkle"]
    for time in [-0.1, 0.0] {
      tracker.observe(partial, time: time, space: space)
    }
    let frame = try XCTUnwrap(tracker.finish().last)
    XCTAssertNil(frame.joints["leftWrist"])
    XCTAssertNotNil(frame.joints["rightWrist"])
    XCTAssertNil(frame.grip)
  }

  func testRejectMovedBodyAndBrokenLimbs() throws {
    let space = camera()
    let tracker = GolferTracker()
    let normal = try body(space)
    tracker.observe(normal, time: -0.2, space: space)
    tracker.observe(normal, time: -0.1, space: space)
    tracker.observe(try body(space, shift: 0.65), time: -0.04, space: space)
    var broken = normal
    broken["rightKnee"] = normal["leftShoulder"]
    tracker.observe(broken, time: -0.01, space: space)
    broken = normal
    broken["rightWrist"] = normal["leftAnkle"]
    tracker.observe(broken, time: 0.01, space: space)
    tracker.observe(normal, time: .nan, space: space)
    tracker.observe(normal, time: 0.005, space: space)
    let frames = tracker.finish()
    XCTAssertEqual(frames.map(\.time), [-0.2, -0.1, 0.01])
    let last = try XCTUnwrap(frames.last)
    XCTAssertNil(last.grip)
    XCTAssertNotNil(last.joints["leftWrist"])
  }

  func testFastWristSwapAndUnusableScale() throws {
    let space = camera()
    let tracker = GolferTracker()
    tracker.observe(try body(space, scale: 3.0), time: -0.2, space: space)
    let normal = try body(space)
    tracker.observe(normal, time: -0.04, space: space)
    tracker.observe(normal, time: -0.01, space: space)
    // The forearm length is unchanged but the wrist moved 40 cm in 8 ms.
    tracker.observe(try body(space, swing: 0.40), time: -0.002, space: space)
    let frames = tracker.finish()
    XCTAssertEqual(frames.map(\.time), [-0.04, -0.01, -0.002])
    XCTAssertNil(try XCTUnwrap(frames.last).grip)
  }
}
