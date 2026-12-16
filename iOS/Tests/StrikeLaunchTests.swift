import Foundation
import XCTest

@testable import SwingScope

final class StrikeLaunchTests: XCTestCase {
  private let distance = hypot(1.6, 1.0)
  private var fov: Double { 2 * atan(1.2 / distance) * 180 / .pi }
  private var tilt: Double { atan2(1.6, 1.0) * 180 / .pi }

  // Synthetic level pinhole camera, 1.6 m above the ball and 1 m across
  // the line. The ball starts 0.4 m behind the center of the frame.
  private func track(
    direction: Double = 1, speed: Double = 46, elevation: Double = 19, azimuth: Double = 3.5,
    phase: Double = 0.66, count: Int = 6, noisy: Bool = false
  ) -> [StrikeSample] {
    let e = elevation * .pi / 180
    let a = azimuth * .pi / 180
    let focal = distance * 960 / 2.4
    return (0...count).map { i in
      let t = max(0, (Double(i) - phase) / 240)
      let x = speed * cos(e) * cos(a) * t
      let y = direction * speed * cos(e) * sin(a) * t
      let z = speed * sin(e) * t - 4.903325 * t * t
      let depth = distance - (y + 1.6 * z) / distance
      let u = direction * (x - 0.4) / depth
      let v = (1.6 * y - z) / (distance * depth)
      let diameter = focal * 0.04267 * pow(1 + u * u + v * v, 0.25) / depth
      let jitter = noisy ? sin(2.1 * Double(i)) : 0
      return StrikeSample(
        x: 479.5 + u * focal + 0.4 * jitter, y: 269.5 + v * focal - 0.35 * jitter,
        diameter: diameter + 0.55 * jitter, time: 73 + Double(i) / 240)
    }
  }

  private func solve(_ samples: [StrikeSample], direction: Double = 1) -> StrikeLaunch? {
    StrikeLaunch.solve(
      samples: samples, width: 960, height: 540, horizontalFOVDegrees: fov,
      downTiltDegrees: tilt, direction: direction)
  }

  func testSubframeImpactAndSignedDirectionFromBothSides() throws {
    for direction in [1.0, -1.0] {
      for phase in [0.05, 0.44, 0.9] {
        let samples = track(direction: direction, azimuth: -4, phase: phase)
        let launch = try XCTUnwrap(solve(samples, direction: direction))
        XCTAssertEqual(launch.impactSeconds, 73 + phase / 240, accuracy: 0.000002)
        XCTAssertLessThan(launch.medianPixelError, 0.04)
        XCTAssertEqual(launch.speedMPS, 46, accuracy: 0.03)
        XCTAssertEqual(launch.elevationDeg, 19, accuracy: 0.06)
        XCTAssertEqual(launch.azimuthDeg, -4, accuracy: 0.06)
      }
    }
  }

  func testNoisyTrackWithMissingFrame() throws {
    var samples = track(noisy: true)
    samples.remove(at: 3)
    let launch = try XCTUnwrap(solve(samples))
    XCTAssertEqual(launch.speedMPS, 46, accuracy: 1)
    XCTAssertEqual(launch.elevationDeg, 19, accuracy: 1)
    XCTAssertEqual(launch.azimuthDeg, 3.5, accuracy: 1)
  }

  func testMissingOrAmbiguousDataIsUnscored() {
    XCTAssertNil(solve([]))
    XCTAssertNil(solve(track(count: 1)))
    XCTAssertNil(solve(track(count: 3)))
    XCTAssertNil(solve(track(speed: 15, count: 4)))
    XCTAssertNil(solve(track(), direction: -1))
    var samples = track()
    samples.insert(samples[2], at: 3)
    XCTAssertNil(solve(samples))
    XCTAssertNil(
      StrikeLaunch.solve(
        samples: track(), width: 960, height: 540, horizontalFOVDegrees: .nan,
        downTiltDegrees: tilt, direction: 1))
    XCTAssertNil(
      StrikeLaunch.solve(
        samples: track(), width: 960, height: 540, horizontalFOVDegrees: fov,
        downTiltDegrees: 5, direction: 1))
  }

  func testBadCentroidOrDiameterInvalidatesTrack() {
    let samples = track()
    let p = samples[2]
    for bad in [
      StrikeSample(x: p.x, y: p.y + 12, diameter: p.diameter, time: p.time),
      StrikeSample(x: p.x, y: p.y, diameter: 1.4 * p.diameter, time: p.time),
      StrikeSample(x: p.x, y: p.y, diameter: .nan, time: p.time),
    ] {
      var corrupted = samples
      corrupted[2] = bad
      XCTAssertNil(solve(corrupted))
    }
  }
}
