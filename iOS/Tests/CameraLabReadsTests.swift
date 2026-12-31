import CoreVideo
import XCTest
import simd

@testable import SwingScope

final class CameraLabReadsTests: XCTestCase {
  private let up = V3(0, 0.8, -0.6)
  private let address = Pixel(400, 270)
  private let blank = [UInt8](repeating: 70, count: 960 * 540)
  private var disk: [UInt8] {
    var image = blank
    for y in -10...10 {
      for x in -10...10 where x * x + y * y <= 100 {
        image[(270 + y) * 960 + 400 + x] = 235
      }
    }
    return image
  }

  private func watch(_ rate: Int, target: Pixel = Pixel(735, 280), height: Double = 0.9) -> LabBallWatch {
    let stream = LabStream(lens: .main, width: 1920, height: 1080, fps: rate, fieldOfView: 70.65)
    return LabBallWatch(stream: stream, setup: LabReadSetup(ball: address, target: target, height: height))
  }

  func testManualGroundScaleAndInvalidSetup() throws {
    let space = try watch(240).geometry(up: up, center: address)
    XCTAssertEqual(space.fx, 480 / tan(70.65 * .pi / 360), accuracy: 0.001)
    XCTAssertEqual(simd_dot(space.up, space.origin), -0.9, accuracy: 1e-7)
    XCTAssertEqual(simd_distance(space.rest, space.origin), 0.021335, accuracy: 1e-7)
    XCTAssertEqual(try XCTUnwrap(space.project(space.rest)).distance(address), 0, accuracy: 1e-6)
    XCTAssertThrowsError(try watch(30).geometry(up: up, center: address))
    XCTAssertThrowsError(try watch(60, height: .nan).geometry(up: up, center: address))
    XCTAssertThrowsError(try watch(60, target: address).geometry(up: up, center: address))
    XCTAssertThrowsError(try watch(60).geometry(up: .zero, center: address))
  }

  func testUltraWideSetupRejectsTinyBallBeforeStartingALiveTake() throws {
    let stream = LabStream(lens: .ultraWide, width: 1920, height: 1080, fps: 60, fieldOfView: 106.2)
    let setup = LabReadSetup(ball: address, target: Pixel(735, 280), height: 0.9)
    let tracker = LabBallWatch(stream: stream, setup: setup)
    let good = try tracker.initialGeometry(up: up)
    XCTAssertEqual(good.fx, 360.4, accuracy: 1.0)
    let distant = V3(0, sqrt(1 - 0.18 * 0.18), -0.18)
    XCTAssertThrowsError(try tracker.initialGeometry(up: distant))
  }

  func testAllSupportedRatesRearmWithoutResamplingAndIgnoreBriefOcclusion() throws {
    let still = disk
    for fps in [60, 120, 240] {
      let dt = 1 / Double(fps)
      var tracker = watch(fps)
      for attempt in 0...1 {
        let origin = Double(attempt) + 10
        for i in 0..<(fps / 2) {
          let image = i == fps / 3 ? blank : still
          XCTAssertNil(tracker.observe(time: origin + Double(i) * dt, image: image, up: up))
        }
        var results = [LabBallWatch.Attempt]()
        for i in (fps / 2)..<fps {
          if let result = tracker.observe(time: origin + Double(i) * dt, image: blank, up: up) {
            results.append(result)
          }
        }
        XCTAssertEqual(results.count, 1)
        let result = try XCTUnwrap(results.first)
        XCTAssertNil(result.issue)
        XCTAssertEqual(result.event, origin + 0.5, accuracy: 1e-7)
        XCTAssertLessThanOrEqual(result.frames.count, 36)
        XCTAssertLessThanOrEqual(try XCTUnwrap(result.frames.first?.time), -0.006)
        XCTAssertGreaterThanOrEqual(try XCTUnwrap(result.frames.last?.time), 0.1)
        for (a, b) in zip(result.frames, result.frames.dropFirst()) {
          XCTAssertEqual(b.time - a.time, dt, accuracy: 1e-7)
        }
        XCTAssertNil(result.reading([]).mph)
      }
    }
  }

  func testLossOfTimingOrMotionInterruptsAnInFlightAttemptAndEmitsOnce() throws {
    for gap in [true, false] {
      let still = disk
      var tracker = watch(120)
      for i in 0..<30 {
        XCTAssertNil(tracker.observe(time: 5 + Double(i) / 120, image: still, up: up))
      }
      XCTAssertNil(tracker.observe(time: 5.25, image: blank, up: up))
      let aborted = try XCTUnwrap(tracker.observe(time: gap ? 5.3 : 5.26, image: blank, up: gap ? up : nil))
      XCTAssertNotNil(aborted.issue)
      XCTAssertNil(aborted.measure().mph)
      XCTAssertEqual(aborted.measure().time, 5.25)
      XCTAssertNil(tracker.interrupt("Stopped"))
    }
  }

  func testLaunchUsesShared3DConfidenceAndTargetCoordinates() throws {
    let space = SwingSpace(fx: 683, fy: 686, cx: 475.5, cy: 272.5, up: V3(0, 1, 0),
      height: 0.721335, origin: V3(0.04, -0.721335, 2.9), radius: 0.021335,
      forward: V3(1, 0, 0), rest: V3(0.04, -0.7, 2.9))
    let test = LabBallWatch.Attempt(event: 10, space: space, frames: [], issue: nil)
    let v = V3(29, 6, -4)
    var samples = [SwingObservation]()
    for time in [-0.012, -0.006, 0, 0.0041, 0.0084, 0.0166, 0.0209, 0.025, 0.0291,
      0.0334, 0.0376, 0.0417, 0.0458, 0.05, 0.0542] {
      let dt = max(0, time + 0.00345)
      let point = space.rest + v * dt - V3(0, 4.903325 * dt * dt, 0)
      samples.append(SwingObservation(time: time, pixel: try XCTUnwrap(space.project(point)),
        confidence: 0.95, diameter: 0.04267 * sqrt(683.0 * 686.0) / point.z))
    }
    let short = test.reading(Array(samples.prefix(7)))
    XCTAssertNil(short.mph)
    XCTAssertNotNil(short.issue)
    let read = test.reading(samples)
    XCTAssertNil(read.issue)
    XCTAssertEqual(try XCTUnwrap(read.mph), simd_length(v) / 0.44704, accuracy: 0.1)
    XCTAssertEqual(try XCTUnwrap(read.direction), atan2(4.0, 29.0) * 180 / .pi, accuracy: 0.01)
    XCTAssertEqual(try XCTUnwrap(read.elevation), atan2(6, hypot(29.0, 4.0)) * 180 / .pi, accuracy: 0.01)
  }
}
